//! KingdomZoneAbility: the tiles that one cast adds are a zone, which goes as a whole or tile by tile.
use super::{Attach, remove, tiles};
use crate::engine::{BattleController as B, InstanceId as Id, ability::AbilityClass};
use crate::entity::{AbilityRef, Assignment, Finished, States};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Kingdom(Arc<Plan>);
#[derive(Debug)]
struct Plan {
    base: Attach,
    most: i32,
    range: String,
    effect: String,
}
#[derive(Clone)]
pub(in crate::parts) struct Zones {
    plan: Arc<Plan>,
    /// m_maxZoneCount
    pub(in crate::parts) most: i32,
    /// m_zones, the oldest first. None of them is empty.
    pub(in crate::parts) all: Vec<Vec<Grid>>,
}

fn zones<'b>(b: &'b mut B, a: &AbilityRef) -> &'b mut Zones {
    b.ability_mut(a).own.get_mut()
}
/// TryFindFirstAttachedAbility of this class.
pub(in crate::parts) fn named(b: &B, id: Id, name: &str) -> Option<AbilityRef> {
    let mut all = b.unit(id).attached.iter();
    all.find(|a| *b.ability(a).meta.name == *name && b.ability(a).own.find::<Zones>().is_some())
        .cloned()
}
/// _BeginZone 3048F94 and _EndZone 3049168 around what `cast` does.
fn zone<T>(b: &mut B, a: &AbilityRef, cast: impl FnOnce(&mut B) -> T) -> T {
    let before = tiles(b, a);
    let done = cast(b);
    let mut new = tiles(b, a);
    new.retain(|at| !before.contains(at));
    if !new.is_empty() {
        zones(b, a).all.push(new);
        // _TrimToMaxZoneCount 304A278
        while zones(b, a).most > 0 && zones(b, a).all.len() > zones(b, a).most as usize {
            remove_zone(b, a, 0);
        }
    }
    done
}
/// CastZoneAtTile 3049598, which says yes to every tile.
pub(in crate::parts) fn cast_zone(b: &mut B, a: &AbilityRef, at: Grid) {
    const UP: u8 = 0;
    let plan = zones(b, a).plan.clone();
    if !plan.effect.is_empty() {
        let index = b.game().unwrap().run.effects.clone().unwrap();
        index.create(b, &plan.effect, Some(b.ability_owner(a)), None, false);
    }
    let area = if plan.range.is_empty() {
        vec![at]
    } else {
        crate::parts::node::envs::box_of(b, (at, UP), &plan.range)
    };
    zone(b, a, |b| {
        for at in area {
            plan.base.attach_tile(b, a, at);
        }
    });
}
/// 3049EB8
fn release(b: &mut B, a: &AbilityRef, at: Grid) {
    if !zones(b, a).all.iter().any(|zone| zone.contains(&at)) {
        remove(b, a, at);
    }
}
/// RemoveZone 304A094
fn remove_zone(b: &mut B, a: &AbilityRef, index: usize) {
    for at in zones(b, a).all.remove(index) {
        release(b, a, at);
    }
}
/// RemoveAllZones 3049FC0
pub(in crate::parts) fn remove_all(b: &mut B, a: &AbilityRef) {
    for index in (0..zones(b, a).all.len()).rev() {
        remove_zone(b, a, index);
    }
}
/// RemoveZoneTiles 3049A78: from the newest zone and its last tile on, and the listeners only after all of them.
pub(in crate::parts) fn remove_tiles(b: &mut B, a: &AbilityRef, tiles: &[Grid]) {
    let mut gone = vec![];
    let all = &mut zones(b, a).all;
    for zone in all.iter_mut().rev() {
        for at in zone.iter().rev().filter(|at| tiles.contains(at)) {
            if !gone.contains(at) {
                gone.push(*at);
            }
        }
        zone.retain(|at| !tiles.contains(at));
    }
    all.retain(|zone| !zone.is_empty());
    for at in gone {
        release(b, a, at);
    }
}

impl Kingdom {
    pub(in crate::parts) fn new(base: Attach, most: i32, range: String, effect: String) -> Self {
        Self(Arc::new(Plan {
            base,
            most,
            range,
            effect,
        }))
    }
}
impl AbilityClass for Kingdom {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0.base)
    }
    fn init_state(&self, own: &mut States) {
        self.0.base.init_state(own);
        own.add(Zones {
            plan: self.0.clone(),
            most: 0,
            all: vec![],
        });
    }
    /// 3048A44
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: Id, data: &Assignment) {
        self.0.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let most = board.int("max_zone_count").unwrap_or(self.0.most);
        zones(b, a).most = most;
    }
    /// 3048B28
    fn attach(&self, b: &mut B, a: &AbilityRef, owner: Id, dummy: bool) {
        self.0.base.attach(b, a, owner, dummy);
        b.register_kingdom(a, true);
    }
    /// 3048CE0
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        b.register_kingdom(a, false);
        self.0.base.detached(b, a);
        zones(b, a).all.clear();
    }
    /// 3048E04
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.0.base.reset(b, a);
        zones(b, a).all.clear();
    }
    /// 3048ED0
    fn cast_on(
        &self,
        b: &mut B,
        a: &AbilityRef,
        target: Option<Id>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        zone(b, a, |b| self.0.base.cast_on(b, a, target, once, first))
    }
    /// 30494EC
    fn cast_direct(&self, b: &mut B, a: &AbilityRef, once: Option<Finished>, first: bool) -> bool {
        zone(b, a, |b| self.0.base.cast_direct(b, a, once, first))
    }
}
