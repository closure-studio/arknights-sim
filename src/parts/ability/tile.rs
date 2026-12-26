//! CastOnTileAbility 3046CCC/3047520. Tile order and input inclusion are independent of unit selection.
use super::ranged::{Plain, Ranged};
use crate::engine::{
    BattleController as B, Spawn, SpawnResult,
    ability::{AbilityClass, Animated, BuffList},
    action::ActionList,
};
use crate::entity::{AbilityRef, Aim, Effects, TargetSource};
use crate::stage::GridPosition as Grid;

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
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, _: &Effects) {
        self.base.shoot(b, a, Aim::Tile(at));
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
    /// AbstractSpawnTokenOnTileAbility 3040680 and SpawnTokenOnTileByIDAbility 30551E4.
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, effects: &Effects) {
        if let Some(target) = b.bottom(at) {
            let effects = Effects {
                actions: Some(self.base.actions.clone()),
                ..effects.clone()
            };
            b.cast_on_target(a, Some(target), &effects);
            if let Some(s) = b.ability_selector(a) {
                b.selector_cast_on(&s, target);
            }
        }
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
