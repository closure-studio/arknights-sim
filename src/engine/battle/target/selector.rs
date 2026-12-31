//! The selectors of a battle (chapter 21 of P5_BATTLE_FRAMEWORK.md): who comes first of those that an ability
//! can have.
use super::super::BattleController;
use super::range::{Ask, RangeData, RangeOptions, RangeRef};
use super::sort::Reference;
use super::trigger::TriggerRef;
use super::{OptionsData, TargetOptions};
use crate::engine::heap::Handle;
use crate::engine::{Blackboard, Flag, Fp, InstanceId, ObjectPtr};
use crate::entity::{BattleSide, RangeId, Targeting};
use crate::math::Vec2;
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) type SelectorRef = Handle<Selector>;

/// A selector as the prefab has it.
#[derive(Clone, Debug)]
pub(crate) struct SelectorData {
    pub class: Arc<dyn SelectorClass>,
    /// The range beside it, which a RangeSelector takes as it awakes (2B18FF4).
    pub range: Option<RangeId>,
    pub my_tile: Option<RangeId>,
    pub children: Vec<crate::entity::SelectorId>,
}

/// One of a projectile, which has it to itself.
#[derive(Clone, Debug)]
pub(crate) struct Search {
    pub class: Arc<dyn SelectorClass>,
    pub range: Option<RangeData>,
    pub my_tile: Option<RangeData>,
    pub children: Vec<Search>,
}

/// What a selector takes from the board of its ability. A search reads that no more.
#[derive(Clone, Debug)]
pub(crate) struct Given {
    /// m_maxTargetNum.
    pub most: usize,
    pub options: Option<Arc<OptionsData>>,
    /// m_maxHpRatio and m_minHpRatio of those that ask for one.
    pub ratios: (Option<Fp>, Option<Fp>),
}

/// A selector in a battle. Whoever resets it last has bound it, as all share the one.
#[derive(Clone)]
pub(crate) struct Selector {
    pub own: crate::entity::States,
    pub class: Arc<dyn SelectorClass>,
    pub ability: Option<crate::entity::AbilityRef>,
    pub owner: ObjectPtr,
    /// For one of a projectile, which object its owner is. Native keeps that itself and never asks whether it is
    /// still the same unit (2B186E8, 2B147F4). 0 for one of a unit, which goes with it.
    pub object: u32,
    pub range: Option<RangeRef>,
    pub my_tile: Option<RangeRef>,
    pub given: Given,
    /// m_targetOptions, for the side that its unit had at the last reset.
    pub options: Option<TargetOptions>,
    /// m_validator: that of the trigger, if one has reset it last.
    extra: Option<TriggerRef>,
    /// m_tmpList: those that a search has already.
    pub taken: Vec<InstanceId>,
    excluded: Vec<InstanceId>,
    pub children: Vec<SelectorRef>,
    pub input: Option<InstanceId>,
    pub coverage: Option<Vec<GridPosition>>,
    pub listening: bool,
}

/// The class of a selector. `crate::parts::target::selector` has them.
pub(crate) trait SelectorClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// SetData (slot 22) with the board of its ability.
    fn read_board(&self, board: &Blackboard) -> Given;
    fn set_data(&self, _: &mut crate::entity::States, board: &Blackboard) -> Given {
        self.read_board(board)
    }
    /// The end of its Reset, once it has its options and its range.
    fn bound(&self, _: &mut BattleController, _: &SelectorRef) {}
    fn can_exclude(&self) -> bool {
        false
    }
    fn reset_parent(&self) -> (bool, bool) {
        (false, true)
    }
    fn extend(&self, b: &mut BattleController, s: &SelectorRef, amount: Fp) {
        b.extend_own_range(s, amount);
    }
    fn tiles(&self, b: &mut BattleController, s: &SelectorRef, at: Vec2) -> Vec<GridPosition> {
        b.selector_tiles(s, at)
    }
    // 2AFF728: a selector can test identity instead of a point in space.
    fn contains_target(&self, b: &BattleController, s: &Selector, target: InstanceId) -> bool {
        s.range
            .as_ref()
            .is_some_and(|range| b.range_holds_target(range, target))
    }
    /// RangeSelector 2B18B9C/C4C checks a point without performing a search.
    fn contains(&self, b: &BattleController, s: &Selector, point: Vec2, origin: bool) -> bool {
        s.range
            .as_ref()
            .is_some_and(|r| b.point_in_range(r, point, origin))
    }
    fn finds_units(&self) -> bool {
        !self.finds_tiles()
    }
    fn finds_tiles(&self) -> bool {
        false
    }
    /// Whether the class is a TileSelector, which some abilities and nodes ask before they search (305A0A4, 327CB9C, 336E1F0).
    fn is_tile_selector(&self) -> bool {
        self.finds_tiles()
    }
    /// ignoreHitRange (slot 9) and forceIgnoreCamouflage (slot 10).
    fn checks_tile_hit_range(&self) -> bool {
        false
    }
    fn ignores_hit_range(&self) -> bool {
        false
    }
    fn takes_camouflaged(&self) -> bool {
        false
    }
    /// DoFindTargets_DISPOSE (slot 13) around `at`: that of a RangeSelector 2B147F8, unless it finds them
    /// without a range.
    fn find_targets(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let mut found = battle.search_range(own, at)?;
        self.post_filter(battle, own, &mut found);
        Some(found)
    }
    /// FindProjectiles_CLEAR (slot 21). Most find none.
    fn find_projectiles(&self, _: &BattleController, _: &Selector) -> Vec<ObjectPtr> {
        Vec::new()
    }
    /// VerifyTarget 2B18CFC: filter the supplied list, then check only its head.
    fn verify_target(
        &self,
        b: &mut BattleController,
        own: &SelectorRef,
        candidates: &mut Vec<InstanceId>,
    ) -> bool {
        self.post_filter(b, own, candidates);
        let Some(&id) = candidates.first() else {
            return false;
        };
        self.validates(b, own, id)
            && b.selector(own)
                .options
                .as_ref()
                .is_none_or(|o| o.verify(b, id))
    }
    /// ValidateTarget (slot 16), before anything is sorted.
    fn validates(&self, battle: &mut BattleController, own: &SelectorRef, id: InstanceId) -> bool {
        battle.common_validates(own, id)
    }
    /// Whom its ability has cast on.
    fn cast_on(&self, _: &mut BattleController, _: &SelectorRef, _: InstanceId) {}
    /// OnPostFilter (slot 40): whom it leaves out, the order and the number.
    fn post_filter(&self, _: &mut BattleController, _: &SelectorRef, _: &mut Vec<InstanceId>) {}
    /// ValidateTile (slot 17) and OnPostFilter of tiles (slot 41).
    fn validates_tile(&self, _: &BattleController, _: &Selector, _: GridPosition) -> bool {
        false
    }
    fn post_filter_tiles(
        &self,
        _: &mut BattleController,
        _: &SelectorRef,
        _: &mut Vec<GridPosition>,
    ) {
    }
}

impl BattleController {
    pub(crate) fn selector_cast_on(&mut self, selector: &SelectorRef, id: InstanceId) {
        self.selector(selector)
            .class
            .clone()
            .cast_on(self, selector, id);
    }
    pub(crate) fn selector_contains(&self, s: &SelectorRef, point: Vec2, origin: bool) -> bool {
        let own = self.selector(s);
        own.class.contains(self, own, point, origin)
    }
    pub(crate) fn selector(&self, selector: &SelectorRef) -> &Selector {
        self.selectors.get(selector)
    }
    pub(crate) fn selector_mut(&mut self, selector: &SelectorRef) -> &mut Selector {
        self.selectors.get_mut(selector)
    }

    pub(super) fn make_selector(
        &mut self,
        data: SelectorData,
        range: Option<RangeRef>,
        my_tile: Option<RangeRef>,
        children: Vec<SelectorRef>,
        owner: ObjectPtr,
    ) -> SelectorRef {
        let given = data.class.read_board(&Blackboard::default());
        self.selectors.insert(Selector {
            own: Default::default(),
            class: data.class,
            owner,
            object: 0,
            range,
            my_tile,
            ability: None,
            given,
            options: None,
            extra: None,
            taken: Vec::new(),
            excluded: Vec::new(),
            children,
            input: None,
            coverage: None,
            listening: false,
        })
    }

    /// SetData and Reset for a projectile, by whom has launched it. Without `made` it gets one of its own.
    pub(crate) fn reset_shot_selector(
        &mut self,
        id: InstanceId,
        made: Option<SelectorRef>,
        search: &Search,
    ) -> SelectorRef {
        let selector = made.unwrap_or_else(|| self.make_shot_selector(search));
        let shot = self.shot(id);
        let ability = shot.ability.as_ref().and_then(|own| own.lock(self));
        let board = Arc::new(self.board(Some(&shot.payload.board)).clone());
        let ability = match ability {
            Some(a) => Targeting {
                board,
                ..self.targeting(a)
            },
            None => Targeting {
                ability: None,
                board,
                purpose: 0,
                range: RangeOptions {
                    id: None,
                    radius: -1.,
                },
            },
        };
        let owner = shot.source;
        self.hand_selector(&selector, owner, id);
        if owner.lock(self).is_some() {
            self.reset_selector(&selector, &ability, None);
        }
        selector
    }

    fn make_shot_selector(&mut self, search: &Search) -> SelectorRef {
        let children = search.children.iter();
        let children = children.map(|own| self.make_shot_selector(own)).collect();
        let range = search.range.clone();
        let range = range.map(|data| self.make_free_range(data));
        let my_tile = search.my_tile.clone().map(|d| self.make_free_range(d));
        let data = SelectorData {
            class: search.class.clone(),
            my_tile: None,
            range: None,
            children: Vec::new(),
        };
        self.make_selector(data, range, my_tile, children, ObjectPtr::NULL)
    }
    fn hand_selector(&mut self, selector: &SelectorRef, owner: ObjectPtr, shot: InstanceId) {
        let object = owner.lock(self).map_or(0, |id| self.unit(id).object);
        let own = self.selector_mut(selector);
        (own.owner, own.object, own.options) = (owner, object, None);
        let children = own.children.clone();
        for range in [own.range.clone(), own.my_tile.clone()]
            .into_iter()
            .flatten()
        {
            self.range_mut(&range).projectile = Some(shot);
        }
        for child in children {
            self.hand_selector(&child, owner, shot);
        }
    }

    pub(crate) fn reference(&self, id: InstanceId) -> Reference {
        Reference {
            id: Some(id),
            side: self.unit(id).side,
            at: self.ability_position(id),
        }
    }
    /// The owner of a selector, 2B147F4.
    pub(crate) fn selector_owner(&self, own: &Selector) -> Option<Reference> {
        let known = |object: &u32| *object != 0;
        let live = own.owner.lock(self);
        let live = live.or_else(|| self.unit_of(Some(own.object).filter(known)?));
        live.map(|id| self.reference(id)).or_else(|| {
            let object = Some(own.object).filter(known)?;
            let (side, at) = self.game()?.last_state(object)?;
            Some(Reference { id: None, side, at })
        })
    }

    /// SetData 2AB6C78 alone.
    pub(crate) fn read_selector_board(&mut self, selector: &SelectorRef, board: &Blackboard) {
        let children = self.selector(selector).children.clone();
        for child in children {
            self.read_selector_board(&child, board);
        }
        let own = self.selectors.get_mut(selector);
        own.given = own.class.set_data(&mut own.own, board);
    }

    /// SetData and then Reset (2AB6C78, 2B15048), for an ability of its unit. `extra` is the trigger that
    /// resets it.
    pub(crate) fn reset_selector(
        &mut self,
        selector: &SelectorRef,
        ability: &Targeting,
        extra: Option<TriggerRef>,
    ) {
        self.read_selector_board(selector, &ability.board);
        self.bind_selector(selector, ability, extra);
    }
    pub(crate) fn bind_selector(
        &mut self,
        selector: &SelectorRef,
        ability: &Targeting,
        extra: Option<TriggerRef>,
    ) {
        let (before, after) = self.selector(selector).class.reset_parent();
        if before {
            self.bind_one(selector, ability, extra.clone());
        }
        for child in self.selector(selector).children.clone() {
            self.bind_selector(&child, ability, extra.clone());
        }
        if after {
            self.bind_one(selector, ability, extra);
        }
    }
    fn bind_one(&mut self, selector: &SelectorRef, ability: &Targeting, extra: Option<TriggerRef>) {
        let own = self.selector_mut(selector);
        own.ability = ability.ability.clone();
        // 2AB6BCC: Reset updates the option hooks, not SetData's limit or thresholds.
        own.given.options = own.class.read_board(&ability.board).options;
        let own = self.selectors.get(selector);
        let owner = own.owner.lock(self).expect("its unit resets it");
        let options = own.given.options.clone().map(|data| {
            // _TryGet of the purpose of the ability (2B152C8).
            let data = OptionsData {
                purpose: ability.purpose,
                ..OptionsData::clone(&data)
            };
            TargetOptions::bind(Arc::new(data), self, owner)
        });
        let own = self.selectors.get_mut(selector);
        (own.options, own.extra) = (options, extra);
        own.excluded.clear();
        for range in [own.range.clone(), own.my_tile.clone()]
            .into_iter()
            .flatten()
        {
            self.reset_range(&range, &ability.range, &ability.board);
        }
        self.selector(selector).class.clone().bound(self, selector);
    }

    /// 2B3A5EC: the selector shares its range's transform, not the position of the query.
    pub(crate) fn selector_position(&self, selector: &SelectorRef) -> Option<Vec2> {
        let range = self.grid_range(self.selector(selector).range.as_ref()?);
        let owner = range.owner.lock(self)?;
        let [x, y, _] = self.through_world(self.range_position(owner, range));
        Some((x, y))
    }

    /// FindTargets_DISPOSE 2B25D3C from where its unit is.
    pub(crate) fn find_targets(&mut self, selector: &SelectorRef) -> Option<Vec<InstanceId>> {
        let own = self.selectors.get(selector);
        let owner = own.owner.lock(self)?;
        let [x, y, _] = self.root_position(owner);
        let input = own.ability.as_ref().and_then(|a| self.input_target(a));
        self.find_targets_at(selector, (x, y), input)
    }
    /// The same from another place, as one of a projectile asks too.
    pub(crate) fn find_targets_at(
        &mut self,
        selector: &SelectorRef,
        at: Vec2,
        input: Option<InstanceId>,
    ) -> Option<Vec<InstanceId>> {
        let class = self.selector(selector).class.clone();
        let saved = std::mem::replace(&mut self.selector_mut(selector).input, input);
        let found = class.find_targets(self, selector, at);
        self.selector_mut(selector).input = saved;
        found
    }

    /// CheckTargetIn 2B18B9C, by where the unit stands.
    pub(crate) fn selector_holds(&self, selector: &SelectorRef, target: InstanceId) -> bool {
        let own = self.selector(selector);
        own.class.contains_target(self, own, target)
    }

    pub(crate) fn find_projectiles(&self, selector: &SelectorRef) -> Vec<ObjectPtr> {
        let own = self.selector(selector);
        own.class.find_projectiles(self, own)
    }

    /// The part of 2B147F8 before its post filter.
    pub(crate) fn search_range(
        &mut self,
        selector: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        self.search_with_range(selector, selector, at)
    }
    /// 2B0F1B8: borrow geometry only. The caller still supplies options and validation.
    pub(crate) fn search_with_range(
        &mut self,
        selector: &SelectorRef,
        from: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let range = self.selector(from).range.clone()?;
        self.search_geometry(selector, &range, at)
    }
    pub(crate) fn search_geometry(
        &mut self,
        selector: &SelectorRef,
        range: &RangeRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let own = self.selectors.get(selector);
        // One that no ability has reset finds no one.
        let options = own.options.clone()?;
        let ask = Ask {
            options: &options,
            by: Some(selector),
        };
        self.find_in_range(range, at, &ask)
    }

    /// RangeSelector.FindTiles 2B16AD0 around where its unit is.
    pub(crate) fn find_tiles(&mut self, selector: &SelectorRef) -> Vec<GridPosition> {
        let Some(owner) = self.selector(selector).owner.lock(self) else {
            return Vec::new();
        };
        let [x, y, _] = self.root_position(owner);
        self.find_tiles_at(selector, (x, y))
    }
    pub(crate) fn find_tiles_at(&mut self, selector: &SelectorRef, at: Vec2) -> Vec<GridPosition> {
        self.selector(selector)
            .class
            .clone()
            .tiles(self, selector, at)
    }
    fn selector_tiles(&mut self, selector: &SelectorRef, at: Vec2) -> Vec<GridPosition> {
        let own = self.selector(selector);
        let Some(range) = own.range.clone() else {
            return Vec::new();
        };
        let mut tiles = self.find_tiles_in_range(&range, at);
        let class = Arc::clone(&own.class);
        tiles.retain(|&tile| class.validates_tile(self, own, tile));
        class.post_filter_tiles(self, selector, &mut tiles);
        tiles
    }

    /// OnAbilityExtendUpdated 2B1668C.
    pub(crate) fn extend_selector(&mut self, selector: &SelectorRef, extend: Fp) {
        self.selector(selector)
            .class
            .clone()
            .extend(self, selector, extend);
    }
    pub(crate) fn extend_own_range(&mut self, selector: &SelectorRef, extend: Fp) {
        if let Some(range) = self.selector(selector).range.clone() {
            self.extend_range(&range, extend, false);
        }
        if let Some(id) = self.selector(selector).owner.lock(self) {
            self.range_changed(id);
        }
    }
    pub(crate) fn exclude_target(&mut self, s: &SelectorRef, id: InstanceId) {
        let list = &mut self.selector_mut(s).excluded;
        if !list.contains(&id) {
            list.push(id);
        }
    }
    pub(crate) fn clear_excluded(&mut self, s: &SelectorRef) {
        self.selector_mut(s).excluded.clear();
    }

    pub(crate) fn validates(&mut self, selector: &SelectorRef, id: InstanceId) -> bool {
        let class = Arc::clone(&self.selectors.get(selector).class);
        class.validates(self, selector, id)
    }

    /// TargetSelector.ValidateTarget 2B25ECC, canSelectCamouflageTarget 306A6C4.
    pub(crate) fn common_validates(&mut self, selector: &SelectorRef, id: InstanceId) -> bool {
        let own = self.selectors.get(selector);
        let Some(owner) = self.selector_owner(own) else {
            return false;
        };
        let tile = GridPosition::from_vector_position(owner.at.0, owner.at.1);
        let near = own.class.ignores_hit_range() || self.in_hit_range(id, owner.id, tile);
        let sees = own
            .ability
            .as_ref()
            .is_some_and(|a| self.sees_camouflage(a));
        let camouflaged =
            !sees && !own.class.takes_camouflaged() && self.is_camouflaged_to(owner.side, id);
        let extra = own.extra.as_ref().zip(owner.id);
        near && !camouflaged
            && extra.is_none_or(|(extra, owner)| {
                let t = self.trigger(extra);
                t.class.validates(self, t, owner, id)
                    || t.class.ignores_free()
                        && own
                            .given
                            .options
                            .as_ref()
                            .is_some_and(|o| o.ignore_target_free)
            })
            && !self.selector(selector).excluded.contains(&id)
    }

    /// 2B26230-54, 2B498F0-4990C: whether `id` is on the other side of `side` now and camouflaged.
    pub(crate) fn is_camouflaged_to(&self, side: BattleSide, id: InstanceId) -> bool {
        side.convert(2) & self.unit(id).side.bit() != 0 && self.is_camouflaged(id)
    }
    /// Entity.isCamouflage 27B5EE4.
    pub(crate) fn is_camouflaged(&self, id: InstanceId) -> bool {
        let flags = &self.unit(id).attributes.flags;
        flags.has(Flag::Camouflage) && !flags.immune(Flag::Invisible)
    }
}
