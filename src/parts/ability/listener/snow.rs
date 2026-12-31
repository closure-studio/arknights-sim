//! Sbell2AttachListenerToTileAbility: snow that its own cast lays, and that moves on or grows when a buff says so.
use super::{Attach, Cast, Live, casted_times, remove};
use crate::engine::{
    BattleController as B, Fp, InstanceId as Id, Spawn, SpawnResult, ability::AbilityClass,
};
use crate::entity::{AbilityRef, Assignment, Dictionary, Finished, States};
use crate::math::DIRECTIONS;
use crate::parts::target::tile::Options;
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Snow(Arc<Plan>);
#[derive(Debug)]
struct Plan {
    base: Attach,
    options: Options,
}
#[derive(Clone)]
struct Field {
    plan: Arc<Plan>,
    /// m_maxExistSnowTileCount and m_s2TokenId
    most: i32,
    token: String,
    /// m_s1SnowTileList
    front: Vec<Grid>,
    /// m_tilesInRange: those of the mode in which somebody asked first since the last reset.
    range: Vec<Grid>,
}
#[derive(Clone, Copy, Debug)]
pub(in crate::parts) enum Command {
    ForgetFront,
    Forward,
    Outward,
    EndTokens,
    ForgetRange,
}

fn field<'b>(b: &'b mut B, a: &AbilityRef) -> &'b mut Field {
    b.ability_mut(a).own.get_mut()
}
/// 3051ACC. Its other lists live only as long as a command.
fn forget(b: &mut B, a: &AbilityRef) {
    let own = field(b, a);
    own.front.clear();
    own.range.clear();
}
/// tilesInRange 3051338
fn range(b: &mut B, a: &AbilityRef) -> Vec<Grid> {
    if field(b, a).range.is_empty() {
        if let Some(selector) = b.mode_selector(b.ability_owner(a)) {
            field(b, a).range = b.find_tiles(&selector);
        }
    }
    field(b, a).range.clone()
}
/// TryFindFirstAttachedAbility of this class.
pub(in crate::parts) fn named(b: &B, id: Id, name: &str) -> Option<AbilityRef> {
    let mut all = b.unit(id).attached.iter();
    all.find(|a| *b.ability(a).meta.name == *name && b.ability(a).own.find::<Field>().is_some())
        .cloned()
}
pub(in crate::parts) fn command(b: &mut B, a: &AbilityRef, command: Command) {
    let plan = field(b, a).plan.clone();
    match command {
        // 30542C0
        Command::ForgetFront => field(b, a).front.clear(),
        Command::Forward => plan.forward(b, a),
        Command::Outward => plan.outward(b, a),
        Command::EndTokens => end_tokens(b, a),
        // 3054368
        Command::ForgetRange => field(b, a).range.clear(),
    }
}
/// CheckToCreateTokenInEndTile 3053EE8, over a copy of the tiles.
fn end_tokens(b: &mut B, a: &AbilityRef) {
    const END: i32 = 4;
    let live = b.ability(a).own.get::<Live>();
    let (casts, max) = (live.casts.clone(), live.max);
    for &(g, Cast { count, .. }) in casts.iter() {
        if b.tile(g).kinds & END != 0 && count == max && b.bottom(g).is_none() {
            remove(b, a, g);
            create_token(b, a, g);
        }
    }
}
/// 3054144, SpawnTokenFreely 2787E88.
fn create_token(b: &mut B, a: &AbilityRef, g: Grid) {
    const LEFT: u8 = 3;
    let (owner, key) = (b.ability_owner(a), field(b, a).token.clone());
    let own = b.character_data(owner);
    if key.is_empty() || own.is_token() || own.linked == 0 {
        return;
    }
    let card = b.find_card(b.unit(owner).player_side, own.linked);
    let Some(card) = card.filter(|&c| b.card_data(c).member.character == key) else {
        return;
    };
    let how = Spawn {
        free: true,
        force: true,
        ..Spawn::default()
    };
    if let SpawnResult::Succeeded(Some(_)) = b.spawn_card(card, g, LEFT, how) {
        // 2788140: ResetRespawnTime(false) takes the period of the panel, without card buffs.
        b.card_mut(card).reset_respawn(false);
    }
}

impl Plan {
    /// _CheckTileFitCoverSnow 3051820: not under a token of its owner.
    fn covers(&self, b: &B, a: &AbilityRef, g: Grid) -> bool {
        let host = b.bottom(g).and_then(|id| b.fetch_host(id));
        host != Some(b.ability_owner(a)) && self.options.accepts(b, g)
    }
    /// MoveManagedS1TileListSnowForward 3051CBC
    fn forward(&self, b: &mut B, a: &AbilityRef) {
        for g in range(b, a) {
            if casted_times(b, a, g).is_some() && !field(b, a).front.contains(&g) {
                field(b, a).front.push(g);
            }
        }
        let (x, y) = DIRECTIONS[usize::from(b.unit(b.ability_owner(a)).direction)];
        let front = field(b, a).front.clone();
        let (mut more, mut snow) = (vec![], Dictionary::<Grid, i32>::default());
        for &g in &front {
            let next = Grid {
                row: g.row + y as i32,
                col: g.col + x as i32,
            };
            if !b.on_map(next) || !self.covers(b, a, next) {
                continue;
            }
            if !front.contains(&next) {
                more.push(next);
            }
            if let Some(n) = casted_times(b, a, g) {
                let n = snow.get(&next).map_or(n, |&old| old.max(n));
                snow.set(next, n);
            }
        }
        field(b, a).front.extend(more);
        self.apply(b, a, &snow, |n, _| n, |old, n, _| old.max(n));
    }
    /// ExpandManagedS2TileListSnowOutward 3052B40
    fn outward(&self, b: &mut B, a: &AbilityRef) {
        let near = range(b, a);
        let live = b.ability(a).own.get::<Live>();
        let max = live.max;
        let outside = live.casts.iter().filter(|(g, _)| !near.contains(g));
        let full = live.casts.iter().filter(|(_, cast)| cast.count == max);
        let full: Vec<_> = full.map(|&(g, _)| g).collect();
        let mut rest = field_most(b, a) - outside.count() as i32;
        // S2SnowTileStruct, whose order 30548AC has no equals.
        let from = b.grid(b.ability_owner(a));
        let mut found: Vec<((i32, i32, i32), Grid, i32)> = vec![];
        for g in full {
            for (x, y) in DIRECTIONS {
                let next = Grid {
                    row: g.row + y as i32,
                    col: g.col + x as i32,
                };
                if !b.on_map(next) || !self.covers(b, a, next) {
                    continue;
                }
                if let Some((.., n)) = found.iter_mut().find(|(_, at, _)| *at == next) {
                    *n += 1;
                    continue;
                }
                let distance = (next.row - from.row).abs() + (next.col - from.col).abs();
                found.push(((distance, next.row, next.col), next, 1));
            }
        }
        found.sort_unstable_by_key(|&(order, ..)| order);
        let mut snow = Dictionary::default();
        for (_, g, n) in found {
            if !near.contains(&g) && casted_times(b, a, g).is_none() {
                if rest < 1 {
                    continue;
                }
                rest -= 1;
            }
            snow.set(g, n);
        }
        self.apply(b, a, &snow, i32::min, |old, n, max| (old + n).min(max));
    }
    /// _S1ApplyCachedSnowTileDict 305261C and _S2ApplyCachedSnowTileDict 3053968: every tile has its count and its
    /// listeners before the first one is cast on.
    fn apply(
        &self,
        b: &mut B,
        a: &AbilityRef,
        snow: &Dictionary<Grid, i32>,
        fresh: fn(i32, i32) -> i32,
        joined: fn(i32, i32, i32) -> i32,
    ) {
        for &(g, n) in snow.iter() {
            let live = b.ability_mut(a).own.get_mut::<Live>();
            let max = live.max;
            if let Some(cast) = live.casts.get_mut(&g) {
                cast.count = joined(cast.count, n, max);
                continue;
            }
            // It has no duration, so its tiles have no timers.
            let (count, until) = (fresh(n, max), Fp::default());
            live.casts.set(g, Cast { count, until });
            self.base.listen(b, a, g);
        }
        for &(g, _) in snow.iter() {
            if let Some(n) = casted_times(b, a, g) {
                self.base.casted(b, a, g, n);
            }
        }
    }
}
fn field_most(b: &B, a: &AbilityRef) -> i32 {
    b.ability(a).own.get::<Field>().most
}

impl Snow {
    pub(in crate::parts) fn new(base: Attach, options: Options) -> Self {
        Self(Arc::new(Plan { base, options }))
    }
}
impl AbilityClass for Snow {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0.base)
    }
    fn init_state(&self, own: &mut States) {
        self.0.base.init_state(own);
        own.add(Field {
            plan: self.0.clone(),
            most: 0,
            token: String::new(),
            front: vec![],
            range: vec![],
        });
    }
    /// 305151C
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: Id, data: &Assignment) {
        self.0.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let most = board.int("max_cast_tile_count").unwrap_or(0);
        let token = board.text("token_key").unwrap_or_default().to_owned();
        let own = field(b, a);
        (own.most, own.token) = (most, token);
    }
    /// 3051664: the target does not matter, and its base hears nothing of it.
    fn cast_on(
        &self,
        b: &mut B,
        a: &AbilityRef,
        _: Option<Id>,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        for g in range(b, a) {
            if self.0.covers(b, a, g) {
                self.0.base.attach_tile(b, a, g);
            }
        }
        true
    }
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.0.base.reset(b, a);
        forget(b, a);
    }
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.0.base.detached(b, a);
        forget(b, a);
    }
}
