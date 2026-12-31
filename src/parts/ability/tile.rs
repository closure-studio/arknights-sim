//! CastOnTileAbility 3046CCC/3047520. Tile order and input inclusion are independent of unit selection.
use super::attack::MultiAttack;
use super::ranged::{Plain, Ranged, track};
use crate::engine::{
    Arg, BattleController as B, Direct, Fp, InstanceId, Routine, Spawn, SpawnResult, Step,
    UnitEvent,
    ability::{AbilityClass, Animated, BuffList},
    action::ActionList,
    wait_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityRef, Aim, Assignment, BattleSide, Effects, HitRef, ProjectileData, States, TargetSource,
};
use crate::stage::{GridPosition as Grid, Member};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Tiles<T> {
    pub base: T,
    pub face: Option<bool>,
    pub include: bool,
    pub root: bool,
}
impl<T: AbilityClass + 'static> AbilityClass for Tiles<T> {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn targets_tiles(&self) -> bool {
        true
    }
    fn update_targets(&self, b: &mut B, a: &AbilityRef, refresh: bool) -> bool {
        let input = b.input_target(a);
        if let Some(id) = input.filter(|_| refresh) {
            b.ability_mut(a).cast.point = b.ability_position(id);
        }
        b.ability_mut(a).cast.tiles.clear();
        let point = b.ability(a).cast.point;
        let center = match b.target_source(a) {
            TargetSource::None => return true,
            TargetSource::Owner => b.ability(a).owner.lock(b).and_then(|id| {
                if self.root {
                    b.root_tile(id).map(Grid::center)
                } else {
                    Some(b.ability_position(id))
                }
            }),
            TargetSource::Input => input.map(|id| b.ability_position(id)),
            TargetSource::Point => Some(point),
            TargetSource::Grid => Some(Grid::from_vector_position(point.0, point.1).center()),
        };
        let mut tiles = if let (Some(s), Some(at)) = (b.ability_selector(a), center) {
            b.find_tiles_at(&s, at)
        } else {
            Vec::new()
        };
        let own = input.filter(|_| self.include);
        if let Some(at) = own.and_then(|id| b.root_tile(id)) {
            if !tiles.contains(&at) {
                tiles.pop();
                tiles.push(at);
            }
        }
        let found = !tiles.is_empty();
        b.ability_mut(a).cast.tiles = tiles;
        found || b.allows_no_target(a)
    }
    fn face(&self, b: &mut B, a: &AbilityRef) {
        self.base.face(b, a);
        if let Some((force, &first)) = self.face.zip(b.ability(a).cast.tiles.first()) {
            b.face_point(b.ability_owner(a), first.center(), force);
        }
    }
    fn cast_on_targets(&self, b: &mut B, a: &AbilityRef, effects: &Effects) -> bool {
        let mut i = 0;
        while let Some(&at) = b.ability(a).cast.tiles.get(i) {
            b.within(
                |ctx| ctx.tile = Some(at),
                |b| b.cast_on_tile(a, at, effects),
            );
            i += 1;
            if !b.ability(a).cast.active {
                break;
            }
            if !b.owner_can_spell(a) {
                b.finish_cast(a, crate::entity::FinishReason::OwnerDead, false);
                break;
            }
        }
        i != 0
    }
}
/// MultiProjectileToTileAbility with `_castToTileOneByOne`: a tile for each spell.
#[derive(Debug)]
pub(crate) struct OneByOne {
    pub base: MultiAttack,
    /// `_fireAttackFinishWhenCastToTileOneByOne`
    pub tells_end: bool,
    /// `_minPostDelayWhenCastToTileOneByOne`
    pub least: f32,
}
/// m_cachedCastTiles.
#[derive(Clone, Default)]
struct Later(Vec<Grid>);
impl AbilityClass for OneByOne {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Later::default());
    }
    /// 304D9A0: without a tile those of the last cast stay.
    fn cast_start(&self, b: &mut B, a: &AbilityRef) {
        self.base.cast_start(b, a);
        let own = b.ability_mut(a);
        if !own.cast.tiles.is_empty() {
            let later = own.cast.tiles.split_off(1);
            own.own.get_mut::<Later>().0 = later;
        }
    }
    /// 304D7C0.
    fn another_spell(&self, b: &mut B, a: &AbilityRef, count: i32) -> bool {
        if !self.base.another_spell(b, a, count) {
            return false;
        }
        let own = b.ability_mut(a);
        let later = &mut own.own.get_mut::<Later>().0;
        if later.is_empty() {
            return false;
        }
        own.cast.tiles = vec![later.remove(0)];
        true
    }
    /// 304ECEC.
    fn wait_postdelay(&self, b: &mut B, a: &AbilityRef) -> Routine {
        let mut waits = !b.ability(a).own.get::<Later>().0.is_empty();
        let (me, tells, least) = (a.clone(), self.tells_end, Fp::from_float(self.least));
        let mut done = false;
        Routine::new(move |b| {
            if std::mem::take(&mut waits) {
                return Step::Yield;
            }
            if std::mem::replace(&mut done, true) {
                return Step::Done;
            }
            if tells {
                let owner = b.ability_owner(&me);
                b.emit(UnitEvent::AttackFinished, owner, Arg::Ability(me.clone()));
            }
            let cast = &b.ability(&me).cast;
            let left = cast.duration - (b.fixed_play_time() - cast.started);
            let left = left.max(least);
            if left.above(Fp::from(0)) {
                Step::Child(wait_for_fixed_seconds_fp(left))
            } else {
                Step::Done
            }
        })
    }
}
/// TriggerTileAbility 305DD3C/305DDB4: no actions; Tile.Trigger rechecks triggerable (2992D78).
#[derive(Debug)]
pub(crate) struct Trigger(pub Animated);
impl AbilityClass for Trigger {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn cast_on_tile(&self, b: &mut B, _: &AbilityRef, at: Grid, _: &Effects) {
        b.trigger_tile(at);
    }
}

#[derive(Debug)]
pub(crate) struct Action {
    pub base: Animated,
    pub actions: ActionList,
}
impl AbilityClass for Action {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn purpose(&self, _: &B, _: &AbilityRef) -> u8 {
        self.actions.purpose()
    }
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, _: Grid, _: &Effects) {
        let owner = b.ability(a).owner;
        b.within(
            |ctx| ctx.target = Some(owner),
            |b| b.run_ability_actions(a, &self.actions),
        );
    }
}
#[derive(Debug)]
pub(crate) struct Projectile {
    pub base: Ranged<Plain>,
    pub clear: bool,
    pub keep: bool,
}
/// `_additionalProjectiles` of a MultiProjectileToTileAbility: that of each spell, the last for the rest (304E5E8).
#[derive(Debug)]
pub(crate) struct Each {
    pub base: Projectile,
    pub shots: Vec<Arc<ProjectileData>>,
}
impl AbilityClass for Each {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        let Some(last) = self.shots.len().checked_sub(1) else {
            self.base.cast_on_tile(b, a, at, effects);
            return;
        };
        let shot = &self.shots[(b.ability(a).cast.spells as usize).min(last)];
        if let Some(id) = self.base.base.own.create(b, a, shot, Aim::Tile(at)) {
            track(b, a, id);
        }
    }
}
#[derive(Debug)]
pub(crate) struct Once(pub Projectile);
#[derive(Clone, Default)]
struct Visited(Vec<Grid>);
impl AbilityClass for Once {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Visited::default());
    }
    // 3056B5C, 305704C: the instance remembers a tile only after the base shot, across Reset.
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        if !b.ability(a).own.get::<Visited>().0.contains(&at) {
            self.0.cast_on_tile(b, a, at, effects);
            b.ability_mut(a).own.get_mut::<Visited>().0.push(at);
        }
    }
}

impl AbilityClass for Projectile {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn cast_start(&self, b: &mut B, a: &AbilityRef) {
        if self.clear {
            b.clear_shots(a);
        }
        if !self.keep {
            self.base.forget_shots(b, a);
        }
        self.base.base.base.cast_start(b, a);
    }
    /// ProjectileToTileAbility is a CastOnTileAbility and no AbstractBasicAttack (32291A4, 314E684, 2B6E530).
    fn damage_node(&self, _: &B, _: &AbilityRef) -> Option<HitRef> {
        None
    }
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, _: &Effects) {
        self.base.shoot(b, a, Aim::Tile(at));
    }
}
impl Action {
    /// AbstractSpawnTokenOnTileAbility 3040680: the occupant takes the actions even on a blacklisted tile.
    fn hit_occupant(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        if let Some(target) = b.bottom(at) {
            let effects = Effects {
                actions: Some(self.actions.clone()),
                ..effects.clone()
            };
            b.cast_on_target(a, Some(target), &effects);
            if let Some(s) = b.ability_selector(a) {
                b.selector_cast_on(&s, target);
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Instance {
    pub base: Action,
    pub member: Option<Member>,
    pub spawn_self: bool,
    pub way: u8,
    pub check: bool,
    pub spawned: BuffList,
    pub side: Option<BattleSide>,
    pub blacklist: Vec<String>,
    pub force: bool,
    pub preprocess: bool,
}
#[derive(Clone, Default)]
struct TokenData {
    index: Option<usize>,
    preprocess: bool,
}
impl AbilityClass for Instance {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn apply_way(&self, _: &B, _: &AbilityRef) -> u8 {
        self.way
    }
    fn init_state(&self, state: &mut States) {
        self.base.init_state(state);
        state.add(TokenData::default());
    }
    /// 30549E0: the process mark belongs to this assignment, not to the cast or tile.
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, id, data);
        let index = self.member.as_ref().map(|m| {
            // Presets with identical data can be renumbered at placement; runtime rows follow them.
            b.running_game()
                .run
                .squad
                .iter()
                .rposition(|d| d.member == *m)
                .expect("a run loads the token of each ability")
        });
        *b.ability_mut(a).own.get_mut() = TokenData {
            index,
            preprocess: self.preprocess,
        };
    }
    /// 3054CD0: force clears the tile but does not bypass CreateRuntimeInstance's checks.
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        self.base.hit_occupant(b, a, at, effects);
        if self.blacklist.iter().any(|key| key == &*b.tile(at).key) {
            return;
        }
        let Some(index) = b.ability(a).own.get::<TokenData>().index else {
            return;
        };
        if self.force {
            b.clear_characters(at);
        }
        let owner = b.unit(b.ability_owner(a));
        let side = owner.player_side;
        let options = Direct {
            check_build: self.check,
            allegiance: Some(self.side.unwrap_or(owner.side)),
            skip_preprocess: !b.ability(a).own.get::<TokenData>().preprocess,
            ..Default::default()
        };
        // 3054E04 reads the owner's direction on each tile, not at assignment.
        let direction = if self.spawn_self { owner.direction } else { 3 };
        let spawned = b.create_runtime_instance(index, at, direction, side, options);
        b.ability_mut(a).own.get_mut::<TokenData>().preprocess = false;
        if let Some(id) = spawned {
            for data in self.spawned.iter() {
                b.give_ability_buff(a, id, data);
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct ById {
    pub base: Action,
    pub key: String,
    pub via_host: bool,
    pub direction: bool,
    pub max: bool,
    pub force: bool,
    pub refresh: bool,
    pub overlay: Option<BuffList>,
    pub spawned: BuffList,
    pub way: u8,
}
impl AbilityClass for ById {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn apply_way(&self, _: &B, _: &AbilityRef) -> u8 {
        self.way
    }
    /// SpawnTokenOnTileByIDAbility 30551E4.
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        self.base.hit_occupant(b, a, at, effects);
        self.spawn(b, a, at);
    }
}

#[derive(Debug)]
pub(super) struct Charged {
    pub base: ById,
    pub name: String,
}

#[derive(Clone, Default)]
struct SpawnCount(i32);

impl AbilityClass for Charged {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(SpawnCount::default());
    }
    // 3055860 / 3055908: both assignment and cast start reset this cast's count.
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, id, data);
        b.ability_mut(a).own.get_mut::<SpawnCount>().0 = 0;
    }
    fn cast_start(&self, b: &mut B, a: &AbilityRef) {
        self.base.cast_start(b, a);
        b.ability_mut(a).own.get_mut::<SpawnCount>().0 = 0;
    }
    // 3040680 / 3055978: the occupant is hit before the charge gate. Count attempts, not cards.
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        self.base.base.hit_occupant(b, a, at, effects);
        if b.ability(a).own.get::<SpawnCount>().0 > 0 {
            let charge = b.named_ability(b.ability_owner(a), &self.name);
            if !charge.is_some_and(|c| super::charge::consume_charge_times(b, &c)) {
                return;
            }
        }
        self.base.spawn(b, a, at);
        b.ability_mut(a).own.get_mut::<SpawnCount>().0 += 1;
    }
}

impl ById {
    fn spawn(&self, b: &mut B, a: &AbilityRef, at: Grid) {
        let Some(owner) = b.ability(a).owner.lock(b).filter(|&id| b.is_character(id)) else {
            return;
        };
        if let Some((list, old)) = self
            .overlay
            .as_ref()
            .zip(b.bottom(at))
            .filter(|&(_, id)| b.alive(id) && b.character_data(id).member.character == self.key)
        {
            for data in list.iter() {
                b.give_ability_buff(a, old, data);
            }
            return;
        }
        let host = if self.via_host {
            let Some(id) = b.fetch_host(owner) else {
                return;
            };
            id
        } else {
            owner
        };
        let Some(c) = b.related_card(host, true) else {
            return;
        };
        if b.card_data(c).member.character != self.key || self.max && b.max_deployed(c) {
            return;
        }
        let dir = if self.direction {
            b.unit(owner).direction
        } else {
            3
        };
        let p = Spawn {
            free: true,
            force: self.force,
            ..Spawn::default()
        };
        if let SpawnResult::Succeeded(Some(id)) = b.spawn_card(c, at, dir, p) {
            if self.refresh {
                b.card_mut(c).remaining = Some(crate::engine::Fp::default());
            }
            for data in self.spawned.iter() {
                b.give_ability_buff(a, id, data);
            }
        }
    }
}
