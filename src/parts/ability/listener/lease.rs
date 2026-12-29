//! TimedTileLeaseAbility: tiles that its owner holds for a while, each until its own time is over.
use super::{Attach, casted_times, remove, selects};
use crate::engine::{BattleController as B, Fp, InstanceId as Id, ability::AbilityClass};
use crate::entity::{AbilityRef, States};
use crate::stage::GridPosition as Grid;

const MAX_CAPACITY: i32 = 128;

#[derive(Clone, Debug)]
pub(crate) struct Lease {
    pub base: Attach,
    pub duration: f32,
    pub duration_key: String,
    pub capacity: i32,
    pub capacity_key: String,
    pub effect: String,
    /// `_rejectNewWhenFull`
    pub rejects: bool,
}
#[derive(Clone)]
struct Held {
    by: Lease,
    duration: Fp,
    capacity: usize,
    /// The one that was refreshed last is at the end.
    tiles: Vec<Tile>,
}
#[derive(Clone)]
struct Tile {
    g: Grid,
    until: Fp,
    /// The key under which it shares its effect.
    effect: String,
}
fn held<'b>(b: &'b mut B, a: &AbilityRef) -> &'b mut Held {
    b.ability_mut(a).own.get_mut()
}

impl Lease {
    /// _TryResolveSetting 305D5C4: a key that the board does not have leaves it without tiles.
    fn setting(&self, b: &B, a: &AbilityRef) -> Option<(Fp, usize)> {
        let board = b.board(Some(&b.ability(a).board));
        let duration = if self.duration_key.is_empty() {
            self.duration
        } else {
            board.number(&self.duration_key)?
        };
        let capacity = if self.capacity_key.is_empty() {
            self.capacity
        } else {
            board.int(&self.capacity_key)?
        };
        let duration = Fp::from_float(duration);
        let valid = duration > Fp::from(0) && (1..=MAX_CAPACITY).contains(&capacity);
        valid.then_some((duration, capacity as usize))
    }
    /// 8437954
    fn hold(&self, b: &mut B, a: &AbilityRef, g: Grid, duration: Option<Fp>) -> bool {
        let now = b.fixed_play_time();
        let own = held(b, a);
        let (duration, capacity) = (duration.unwrap_or(own.duration), own.capacity);
        if capacity == 0 || duration <= Fp::from(0) {
            return false;
        }
        if self.rejects {
            expire(b, a, now);
        }
        let tiles = &mut held(b, a).tiles;
        if let Some(at) = tiles.iter().position(|own| own.g == g) {
            let own = tiles.remove(at);
            let until = now + duration;
            tiles.push(Tile { until, ..own });
            return true;
        }
        // _TryAttachLeaseTile 305D728
        if self.rejects && tiles.len() >= capacity
            || casted_times(b, a, g).is_some()
            || !self.base.attach_tile(b, a, g)
        {
            return false;
        }
        if held(b, a).tiles.len() >= capacity {
            end(b, a, 0);
        }
        let mut effect = self.effect.clone();
        if !effect.is_empty() {
            // ResolveSharedEffectKey 299C8E4
            let index = b.game().unwrap().run.effects.clone().unwrap();
            effect = index
                .replaced(b, &self.effect, Some(b.ability_owner(a)))
                .into();
        }
        if !effect.is_empty() {
            b.share_tile_effect(g, &effect, a, false);
        }
        let until = now + duration;
        held(b, a).tiles.push(Tile { g, until, effect });
        true
    }
}
/// _ClearLeaseState 305CF48 leaves the tiles themselves to its base.
fn forget(b: &mut B, a: &AbilityRef) {
    for own in std::mem::take(&mut held(b, a).tiles) {
        b.release_tile_effect(own.g, &own.effect, a);
    }
}
/// _ReleaseLease 8438660
fn end(b: &mut B, a: &AbilityRef, at: usize) {
    let own = held(b, a).tiles.remove(at);
    b.release_tile_effect(own.g, &own.effect, a);
    remove(b, a, own.g);
}
/// Expire 8438088: the one whose time is over first, and of those the one that was refreshed first.
fn expire(b: &mut B, a: &AbilityRef, now: Fp) {
    loop {
        let tiles = held(b, a).tiles.iter().enumerate();
        let over = tiles.filter(|(_, own)| own.until <= now);
        let Some((at, _)) = over.min_by_key(|(_, own)| own.until) else {
            return;
        };
        end(b, a, at);
    }
}
/// The first one with this name. 67A3AE4 asks for the class before the name.
pub(crate) fn named(b: &B, owner: Id, name: &str) -> Option<AbilityRef> {
    let is = |a: &&AbilityRef| {
        let own = b.ability(a);
        own.own.find::<Held>().is_some() && *own.meta.name == *name
    };
    b.unit(owner).attached.iter().find(is).cloned()
}
/// RefreshLease 305D054 and, for a time of its own, 305D34C.
pub(crate) fn refresh(b: &mut B, a: &AbilityRef, g: Grid, duration: Option<Fp>) -> bool {
    let by = held(b, a).by.clone();
    selects(b, a, g) && by.hold(b, a, g, duration)
}
impl AbilityClass for Lease {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Held {
            by: self.clone(),
            duration: Fp::from(0),
            capacity: 0,
            tiles: vec![],
        });
    }
    /// 305CB40
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.base.reset(b, a);
        forget(b, a);
        let (duration, capacity) = self.setting(b, a).unwrap_or_default();
        let own = held(b, a);
        (own.duration, own.capacity) = (duration, capacity);
    }
    /// 305CA54
    fn tick_ability(&self, b: &mut B, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        let now = b.fixed_play_time();
        expire(b, a, now);
    }
    /// 305CED4
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        forget(b, a);
    }
}
