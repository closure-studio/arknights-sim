//! AuraHitBehaviour (cs 222285): whoever is within its colliders and passes its check is hit once, and is let go
//! when it leaves them.
use super::hit::Around;
use crate::engine::projectile::{ProjectilePart, Scaling, Touch};
use crate::engine::{
    BattleController, Checks, Fp, InstanceId, ObjectPtr, OptionsData, RangeRef, Shape,
    TargetOptions, Validator,
};
use crate::engine::{BattleEvent::AttackTilesUpdated, Listener, RangeData, RangeOptions};
use crate::entity::{Aim, PartPath, PartRef, States, Toucher};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

fn at(b: &BattleController, me: PartRef) -> Grid {
    let [x, y, _] = b.shot(me.projectile).position;
    Grid::from_vector_position(x, y)
}
#[derive(Clone, Default)]
struct Batch {
    range: Option<RangeRef>,
    tiles: Arc<[Grid]>,
    anchor: Option<Grid>,
    source: Option<ObjectPtr>,
    uid: u32,
    listener: Option<Listener>,
}
impl Batch {
    fn init(b: &mut BattleController, me: PartRef, range: Option<&RangeData>) {
        let old = b.shot_part_mut::<Self>(me).range.take();
        let range = range.map(|data| {
            let range = b.shot_range(me.projectile, data, old);
            let board = b.board(Some(&b.shot(me.projectile).payload.board)).clone();
            b.reset_range(
                &range,
                &RangeOptions {
                    id: None,
                    radius: 0.,
                },
                &board,
            );
            range
        });
        *b.shot_part_mut(me) = Self {
            range,
            ..Self::default()
        };
    }
    fn rebuild(b: &mut BattleController, me: PartRef, dir: u8, defer: bool) {
        let own = b.shot_part::<Self>(me);
        let Some(range) = own.range.clone() else {
            return;
        };
        let tile = at(b, me);
        let tiles = own.tiles.clone();
        b.set_shot_tiles(&range, tile, &tiles, dir);
        b.shot_part_mut::<Self>(me).anchor = Some(tile);
        if defer {
            b.retire_after_physics(&range, me.projectile);
        } else {
            // Snapshot._FlushColliderBatch 2EC5A2C disables the old boxes immediately.
            b.destroy_pending(&range, false);
        }
    }
    fn stop(b: &mut BattleController, me: PartRef) {
        let own = b.shot_part_mut::<Self>(me);
        own.tiles = Arc::default();
        if let Some(listener) = own.listener.take() {
            b.events.forget(AttackTilesUpdated, &listener);
        }
        Self::rebuild(b, me, 0, false);
    }
}
/// 2EC49F8: absolute grid positions are sampled once, not when it reaches the target.
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub range: Option<RangeData>,
    pub reanchor: bool,
}
impl ProjectilePart for Snapshot {
    fn init_state(&self, s: &mut States) {
        s.add(Batch::default());
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        Batch::init(b, me, self.range.as_ref());
        if let Some(id) = b.shot_source(me.projectile) {
            let tiles = b.attack_range_tiles(id, false);
            b.shot_part_mut::<Batch>(me).tiles = tiles;
        }
    }
    fn born(&self, b: &mut BattleController, me: PartRef) {
        Batch::rebuild(b, me, 0, false);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        if self.reanchor
            && b.shot_part::<Batch>(me)
                .anchor
                .is_some_and(|tile| tile != at(b, me))
        {
            Batch::rebuild(b, me, 0, false);
        }
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        Batch::stop(b, me);
    }
}

/// RespawnProjectileAuraBehaviour 2EB8C10. Collision ownership stays with the original part.
#[derive(Clone, Debug)]
pub(crate) struct Respawn {
    pub base: AuraHit,
    pub range: Option<RangeData>,
    pub direction: String,
    pub track: bool,
    pub verify: bool,
    pub buffs: crate::engine::ability::BuffList,
}
impl Respawn {
    fn refresh(&self, b: &mut BattleController, me: PartRef, force: bool) {
        let batch = b.shot_part::<Batch>(me);
        let source = if batch.uid != 0 {
            b.attack_ranges()
                .iter()
                .map(|r| r.id)
                .find(|&id| b.character(id).card_uid == batch.uid && b.alive(id))
        } else {
            b.shot_source(me.projectile)
                .filter(|&id| b.is_character(id) && b.alive(id))
        };
        let ptr = source.map(|id| ObjectPtr::new(b, id));
        if !force && ptr == batch.source && batch.anchor == Some(at(b, me)) {
            return;
        }
        let tiles = source
            .and_then(|id| b.attack_ranges().iter().find(|r| r.id == id))
            .map(|row| row.current.clone())
            .unwrap_or_default();
        let dir = source.map_or(0, |id| {
            b.shared_data(id)
                .int(&self.direction)
                .filter(|v| (0..4).contains(v))
                .map(|v| v as u8)
                .unwrap_or(b.unit(id).direction)
        });
        let batch = b.shot_part_mut::<Batch>(me);
        batch.source = ptr;
        batch.tiles = tiles;
        Batch::rebuild(b, me, dir, true);
    }
}
impl ProjectilePart for Respawn {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.base)
    }
    fn init_state(&self, s: &mut States) {
        self.base.init_state(s);
        s.add(Batch::default());
    }
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.base.init(b, me, start, target);
        Batch::init(b, me, self.range.as_ref());
        let id = me.projectile;
        let uid = b
            .shot_source(id)
            .filter(|&x| self.track && b.is_character(x))
            .map_or(0, |x| b.character(x).card_uid);
        b.shot_part_mut::<Batch>(me).uid = uid;
        if uid != 0 {
            let this = self.clone();
            let listener: Listener = Arc::new(move |b, (unit, _)| {
                if unit.is_some_and(|x| b.character(x).card_uid == uid) && !b.shot(id).stopped {
                    this.refresh(b, me, true);
                }
            });
            b.events.listen(AttackTilesUpdated, false, &listener);
            b.shot_part_mut::<Batch>(me).listener = Some(listener);
        }
        self.refresh(b, me, true);
    }
    fn register_extra(&self, b: &mut BattleController, me: PartRef) {
        b.register_buffs(me.projectile, &self.buffs, true);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.refresh(b, me, false);
        if self.verify && b.shot_part::<Waiting>(me).ticks + 1 >= self.base.ticks {
            let targets = b
                .shot(me.projectile)
                .payload
                .given
                .iter()
                .filter_map(|(p, _)| p.lock(b))
                .collect::<Vec<_>>();
            for id in targets {
                if !Self::valid(b, me, id) {
                    AuraHit::leave(b, me, id);
                    let ptr = ObjectPtr::new(b, id);
                    b.shot_part_mut::<Waiting>(me).refused.push(ptr);
                }
            }
        }
        self.base.tick(b, me, dt);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        Batch::stop(b, me);
        self.base.stopped(b, me);
    }
}
impl Respawn {
    fn valid(b: &BattleController, me: PartRef, id: InstanceId) -> bool {
        b.alive(id) && AuraHit::options(b, me).verify_any_side(b, id)
    }
}

/// ForcerSkill2HitBehaviour.OnTick 2EA7680: run the aura before checking balance.
#[derive(Debug)]
pub(crate) struct Forcer(pub AuraHit);
impl ProjectilePart for Forcer {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.0)
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.0.tick(b, me, dt);
        let Some(id) = b.shot_target(me.projectile).filter(|&id| b.alive(id)) else {
            return;
        };
        if !b.is_enemy(id) || b.enemy(id).state() != Some(crate::engine::EnemyState::Unbalance) {
            b.stop_shot(me.projectile);
        }
    }
}

/// ScalableAuraHitBehaviour: for a while its circle grows with the time. Its effect draws nothing.
#[derive(Debug)]
pub(crate) struct Growing {
    pub base: AuraHit,
    pub per_second: f32,
    /// Whether `_effectKey` names one: without it no time runs (2EBA7C0, 2EBA9FC).
    pub shown: bool,
}
#[derive(Clone, Default)]
struct Growth {
    /// m_startRadius, which stays without a `projectile_range`.
    radius: Fp,
    per_second: Fp,
    time: Fp,
    /// m_moveTimer, while it is valid.
    left: Option<Fp>,
    by: Fp,
}
impl Growing {
    fn start(b: &mut BattleController, me: PartRef) {
        let own = b.shot_part_mut::<Growth>(me);
        own.left = Some(own.time).filter(|time| time.above(Fp::from(0)));
    }
    fn extend(b: &mut BattleController, me: PartRef, by: Fp) {
        if let Some(range) = b.shot_part::<Waiting>(me).range.clone() {
            b.extend_range(&range, by, false);
        }
    }
}
impl ProjectilePart for Growing {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Growth::default());
    }
    /// 2EBA38C. The timer goes on.
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.base.init(b, me, start, target);
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        // A text has a range, and counts as 1.
        let radius = board
            .has("projectile_range")
            .then(|| Fp::from_float(board.number("projectile_range").unwrap_or(1.)));
        let rate = Fp::from_float(board.number("value").unwrap_or(self.per_second));
        let time = Fp::from_float(board.number("remaining_time").unwrap_or(0.));
        let own = b.shot_part_mut::<Growth>(me);
        own.radius = radius.unwrap_or(own.radius);
        own.per_second = own.radius * rate;
        (own.time, own.by) = (time, Fp::from(0));
    }
    fn born(&self, b: &mut BattleController, me: PartRef) {
        self.base.born(b, me);
        if self.shown && self.base.enable_on_reach.is_none() {
            Self::start(b, me);
        }
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        self.base.reached(b, me);
        if self.shown && self.base.enable_on_reach.is_some() {
            Self::start(b, me);
        }
    }
    /// 2EBAD80.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.base.tick(b, me, dt);
        let shot = b.shot(me.projectile);
        if shot.stopped || self.base.enable_on_reach.is_some() && !shot.reached {
            return;
        }
        let own = b.shot_part_mut::<Growth>(me);
        let Some(left) = own.left.map(|left| left - dt) else {
            return;
        };
        own.left = Some(left).filter(|left| *left > Fp::from(0));
        if own.left.is_some() {
            own.by = own.by + own.per_second * dt;
            let by = own.by;
            Self::extend(b, me, by);
        }
    }
    /// 2EBAB8C.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.base.stopped(b, me);
        b.shot_part_mut::<Growth>(me).left = None;
        Self::extend(b, me, Fp::from(0));
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AuraHit {
    pub options: Arc<OptionsData>,
    pub check: Option<Validator>,
    pub around: Around,
    /// 2E9A01C: collect under the behaviour, not necessarily under its range.
    pub enable_on_reach: Option<PartPath>,
    /// `_hitTargetNoDamage`.
    pub harmless: bool,
    /// How many ticks lie between two checks of those whom it has refused: `_tickInterval`, or 10.
    pub ticks: u32,
}
#[derive(Clone, Default)]
struct Waiting {
    range: Option<RangeRef>,
    options: Option<TargetOptions>,
    /// m_collisionHandlerInited.
    watches: bool,
    ticks: u32,
    /// m_invalidTarget: they are within and not taken.
    refused: Vec<ObjectPtr>,
    valid: Vec<InstanceId>,
    checks: Checks,
}
impl AuraHit {
    pub(super) fn occupied(b: &BattleController, me: PartRef) -> bool {
        !b.shot_part::<Waiting>(me).valid.is_empty()
    }
    fn options(b: &BattleController, me: PartRef) -> &TargetOptions {
        let own = &b.shot_part::<Waiting>(me).options;
        own.as_ref().expect("Init has bound it")
    }
    fn watch(b: &mut BattleController, me: PartRef) {
        b.shot_part_mut::<Waiting>(me).watches = true;
        b.watch_part(me, b.shot_part::<Waiting>(me).range.clone());
    }
    /// _DoTargetCheckAndEnter 2E980E4: false for one that it does not take now.
    fn enter(&self, b: &mut BattleController, me: PartRef, target: InstanceId) -> bool {
        let id = me.projectile;
        let takes = b.alive(target)
            && Self::options(b, me).verify_any_side(b, target)
            && self.check.as_ref().is_none_or(|check| {
                // 2E99F7C: it asks for no side.
                let mut checks = std::mem::take(&mut b.shot_part_mut::<Waiting>(me).checks);
                let takes = b.shot_validates(id, (check, &mut checks), target, true);
                b.shot_part_mut::<Waiting>(me).checks = checks;
                takes
            });
        if !takes {
            return false;
        }
        // 2E982C8: validTargets is a set, independent of the hit history.
        let valid = &mut b.shot_part_mut::<Waiting>(me).valid;
        if !valid.contains(&target) {
            valid.push(target);
        }
        if self.harmless {
            b.scale_damage(id, Fp::from(0), Scaling::default());
        }
        b.hit_with(id, target, false);
        true
    }
    /// _DoTargetExit 2E985F0.
    fn leave(b: &mut BattleController, me: PartRef, id: InstanceId) {
        if !b.shot(me.projectile).stopped {
            let ptr = ObjectPtr::new(b, id);
            let own = b.shot_part_mut::<Waiting>(me);
            own.valid.retain(|&target| target != id);
            own.refused.retain(|own| *own != ptr);
            b.hit_target_left(me.projectile, id);
        }
    }
}
impl ProjectilePart for AuraHit {
    fn init_state(&self, own: &mut States) {
        own.add(Waiting::default());
    }
    /// 2E99DBC.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let options = b.shot_options(me.projectile, self.options.clone());
        let range = b.shot_part::<Waiting>(me).range.clone();
        let range = self.around.reset(b, me, range, false);
        let mut checks = Checks::new();
        if let Some(check) = &self.check {
            let board = b.board(Some(&b.shot(me.projectile).payload.board));
            check.set_data(board, &mut checks);
        }
        *b.shot_part_mut(me) = Waiting {
            checks,
            range,
            options: Some(options),
            ..Waiting::default()
        };
        if let Some(path) = self.enable_on_reach {
            b.set_aura_colliders(me.projectile, path, false, true);
        } else {
            Self::watch(b, me);
        }
    }
    /// 2E98E04 and _UpdateInvalidTarget 30725BC, which walks backwards.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let mut checks = std::mem::take(&mut b.shot_part_mut::<Waiting>(me).checks);
        b.tick_checks(&mut checks, dt);
        b.shot_part_mut::<Waiting>(me).checks = checks;
        if let Some(path) = self
            .enable_on_reach
            .filter(|_| !b.shot_part::<Waiting>(me).watches)
        {
            if b.shot(me.projectile).reached {
                Self::watch(b, me);
                b.set_aura_colliders(me.projectile, path, true, false);
            }
            return;
        }
        let own = b.shot_part_mut::<Waiting>(me);
        own.ticks += 1;
        if own.ticks < self.ticks {
            return;
        }
        own.ticks = 0;
        for ptr in own.refused.clone().into_iter().rev() {
            if ptr.lock(b).is_none_or(|id| self.enter(b, me, id)) {
                let own = b.shot_part_mut::<Waiting>(me);
                own.refused.retain(|other| *other != ptr);
            }
        }
    }
    /// 2E994DC: nobody leaves it after its end.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        b.clear_part(me);
        let own = b.shot_part_mut::<Waiting>(me);
        own.valid.clear();
        own.refused.clear();
    }
    fn colliders(&self, b: &BattleController, me: PartRef) -> Vec<Shape> {
        self.around
            .shapes(b, b.shot_part::<Waiting>(me).range.as_ref())
    }
    /// 2E98898, 2E98B80.
    fn touch(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let (Touch::Enter(id) | Touch::Exit(id)) = what else {
            if what == Touch::Border {
                b.stop_at_border(me);
            }
            return;
        };
        if !b.unit(id).in_layer_mask(Self::options(b, me).side_mask) {
            return;
        }
        let entered = what == Touch::Enter(id);
        if !entered {
            // 2E98CE4: at once, whoever it still meets with another collider. The handler behind it drops a unit
            // that has been recycled.
            let own = b.shot_part_mut::<Waiting>(me);
            own.valid.retain(|&target| target != id);
        }
        b.handle_contact(&Toucher::Part(me), id, entered, |b, id| {
            if !entered {
                Self::leave(b, me, id);
            } else if !self.enter(b, me, id) {
                let ptr = ObjectPtr::new(b, id);
                b.shot_part_mut::<Waiting>(me).refused.push(ptr);
            }
        });
    }
}
