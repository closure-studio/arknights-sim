//! Building is separate from finding a card, checking an operation and charging the player.
use super::{BattleController, Fp, InstanceId as Id, PlayerSide as Side, Reason, deck::CardRef};
use crate::engine::{BuffEvent, ObjectPtr, PeriodicTicker, context::Layer};
use crate::entity::{
    Attribute, BattleSide, Character, Flags, TalentInstance,
    card::{Deployment, Grant},
};
use crate::stage::{GridPosition as Grid, squad::CharacterData};
use crate::trace::Event;
use std::sync::Arc;

#[derive(Clone, Copy, Default)]
pub(crate) struct Spawn {
    pub manual: bool,
    pub strict: bool,
    pub free: bool,
    pub force: bool,
    pub ignore_advanced: bool,
    pub ignore_host: bool,
    pub force_reduce: bool,
    pub dont_update: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnResult {
    Rejected,
    Succeeded(Option<Id>),
}
struct Build {
    data: usize,
    side: Side,
    tile: Grid,
    direction: u8,
    volume: i32,
    price: i32,
    dummy: bool,
    preset: bool,
}
impl BattleController {
    /// A valid pointer need not identify a live unit (2996D04).
    pub(crate) fn bottom(&self, at: Grid) -> Option<Id> {
        self.game()?
            .slots
            .get(&(at.row, at.col))?
            .iter()
            .find_map(|p| p.lock(self))
    }
    pub(super) fn first_character(&self, uid: u32) -> Option<Id> {
        self.tables()
            .of_type(false)
            .iter()
            .copied()
            .find(|&id| self.character_data(id).member.card == uid)
    }
    /// Character.FetchHost 2B6171C does not reject zero before the comparison.
    pub(crate) fn fetch_host(&self, id: Id) -> Option<Id> {
        if !self.is_character(id) || !self.character_data(id).is_token() {
            return None;
        }
        let uid = self.character(id).card_uid;
        self.tables()
            .of_side(BattleSide::Ally)
            .iter()
            .copied()
            .find(|&other| {
                !self.is_enemy(other)
                    && !self.character_data(other).is_token()
                    && self.character_data(other).linked == uid
            })
    }
    pub(crate) fn tokens(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let uid = self.character(id).card_uid;
        self.tables().all().iter().copied().filter(move |&other| {
            uid != 0
                && !self.is_enemy(other)
                && !self.character(other).predefined
                && self.character_data(other).is_token()
                && self.character_data(other).linked == uid
        })
    }
    pub(crate) fn token_or_host(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let token = self.character_data(id).is_token();
        self.fetch_host(id)
            .into_iter()
            .chain(self.tokens(id).take(if token { 0 } else { usize::MAX }))
    }
    pub(crate) fn token_or_host_valid(&self, id: Id) -> bool {
        self.token_or_host(id).next().is_some()
    }
    pub(crate) fn host_attack(&self, id: Id) -> Option<Fp> {
        if !self.is_character(id) {
            return None;
        }
        let own = self.character_data(id);
        if !own.is_token() || own.linked == 0 || self.unit(id).atk().near(Fp::default()) {
            return None;
        }
        if let Some(host) = self.first_character(own.linked) {
            return Some(self.unit(host).atk());
        }
        let c = self.find_card(self.unit(id).player_side, own.linked)?;
        Some(self.card(c).snapshot.get(Attribute::Atk))
    }
    /// CanBuildOrOverlap (2BED504): unlike the later check, the first check also sees a dying stack.
    pub(super) fn can_overlap(
        &self,
        at: Grid,
        d: &CharacterData,
        condition: &Deployment,
        manual: bool,
    ) -> bool {
        let Some(bottom) = self.bottom(at) else {
            return !condition.needs_target;
        };
        if condition.try_overlap {
            return true;
        }
        let target = self.character_data(bottom);
        let linked = (target.linked != 0 && target.linked == d.member.card)
            || (d.linked != 0 && d.linked == target.member.card);
        target
            .deployment
            .overlap
            .accepts(&d.member.character, d.profession, linked)
            && self.tile_allows_overlap(at, manual)
    }
    fn tile_allows_overlap(&self, at: Grid, manual: bool) -> bool {
        let tile = self.tile(at);
        tile.overlap && (manual || !tile.manual_overlap)
    }
    pub(crate) fn exclude_from_tile_reset(&mut self, id: Id, add: bool) {
        self.mode.clone().exclude_from_tile_reset(self, id, add);
    }
    pub(crate) fn extra_buildable(&self, at: Grid, card: Option<CardRef>) -> bool {
        self.mode.extra_buildable(
            self,
            at,
            card.map(|c| (c.side, self.card_data(c).member.card)),
        )
    }
    fn check_cell(
        &self,
        at: Grid,
        c: CardRef,
        manual: bool,
        ignore_advanced: bool,
        ignore_type: bool,
    ) -> bool {
        if !self.on_map(at) {
            return false;
        }
        let q = &self.card(c).condition;
        let tile = self.tile(at);
        let mask = if manual {
            q.manual_type.unwrap_or(q.buildable)
        } else {
            q.buildable
        };
        if tile.kinds & q.ignore_types == 0
            && tile.buildable & mask == 0
            && !(ignore_type && tile.buildable != 0)
            && !(tile.buildable == 0 && self.mode.allow_none_buildable_type(self, at))
        {
            return false;
        }
        if !ignore_advanced && tile.conditions & !q.advanced != 0 {
            return false;
        }
        if c.side != Side::Default
            && tile.players != 0
            && (tile.players == 255 || tile.players & (1 << c.side as i32) == 0)
        {
            return false;
        }
        if !self.can_overlap(at, self.card_data(c), q, manual) {
            return false;
        }
        if q.tile_key
            .as_deref()
            .is_some_and(|k| k != tile.key.as_ref())
        {
            return false;
        }
        for gate in &q.conditions {
            if tile.kinds & gate.excluded > 0
                || gate.buildable.is_some_and(|v| v & !tile.buildable != 0)
                || gate
                    .passable
                    .is_some_and(|v| v & !i32::from(tile.passable) != 0)
                || gate.advanced.is_some_and(|v| v & !tile.conditions != 0)
            {
                return false;
            }
        }
        if q.forbid_walk
            && self
                .units_on(at)
                .into_iter()
                .any(|id| self.is_enemy(id) && self.on_ground(id))
        {
            if !q.allow_walk_in_host {
                return false;
            }
            let Some(host) = self.first_character(self.card_data(c).linked) else {
                return false;
            };
            if !self.attack_contains(host, at.center(), false) {
                return false;
            }
        }
        self.extra_buildable(at, Some(c))
    }
    pub(crate) fn footprint(&self, range: &str, at: Grid, direction: u8) -> Vec<Grid> {
        self.game().unwrap().run.ranges[range]
            .tiles
            .iter()
            .map(|g| {
                let (x, y) = super::turned_up(g.center(), (4 - direction) % 4);
                Grid {
                    row: at.row + y as i32,
                    col: at.col + x as i32,
                }
            })
            .collect()
    }
    /// 2BF1820: this answers whether *any* facing works. The requested facing survives unchanged.
    pub(crate) fn can_deploy(&self, c: CardRef, at: Grid, p: Spawn) -> bool {
        let q = &self.card(c).condition;
        if !self.card_data(c).is_token() && q.occupy > self.remaining(c.side) {
            return false;
        }
        if !p.free && (q.in_host || q.outside_host || q.host_ability.is_some()) {
            let Some(host) = self.first_character(self.card_data(c).linked) else {
                return false;
            };
            if let Some(name) = &q.host_ability {
                let a = self.named_ability(host, name);
                let selector = a.and_then(|a| self.ability_selector(&a));
                if !selector.is_some_and(|s| self.selector_contains(&s, at.center(), false)) {
                    return false;
                }
            }
            let (inside, outside) = (q.in_host, q.outside_host);
            if inside || outside {
                let contains = self.attack_contains(host, at.center(), false);
                if inside && !contains || outside && contains {
                    return false;
                }
            }
        }
        (0..4).any(|direction| self.check_facing(c, at, direction, p, false))
    }
    pub(crate) fn check_facing(
        &self,
        c: CardRef,
        at: Grid,
        direction: u8,
        p: Spawn,
        ignore_type: bool,
    ) -> bool {
        if self
            .card(c)
            .condition
            .extra_range
            .as_ref()
            .is_some_and(|range| {
                self.footprint(range, at, direction)
                    .into_iter()
                    .any(|cell| {
                        cell != at && !self.check_cell(cell, c, p.manual, false, ignore_type)
                    })
            })
        {
            return false;
        }
        self.check_cell(at, c, p.manual, p.ignore_advanced, ignore_type)
    }
    /// 2B65104/2B657DC: a failed spawn cannot roll back the old instance's departure.
    pub(crate) fn move_like_respawn(
        &mut self,
        id: Id,
        at: Grid,
        direction: u8,
        external: bool,
        force: bool,
    ) -> SpawnResult {
        let side = if external {
            Side::Default
        } else {
            self.unit(id).player_side
        };
        let uid = self.character(id).card_uid;
        let data = self.character(id).data;
        let reason = if external {
            Reason::MoveLikeRespawnExternal
        } else {
            Reason::MoveLikeRespawnSelf
        };
        self.finish_me(id, reason);
        let Some(c) = self.find_card(side, uid) else {
            return SpawnResult::Rejected;
        };
        let result = self.spawn_card(
            c,
            at,
            direction,
            Spawn {
                free: true,
                ignore_advanced: true,
                force: external && force,
                ..Spawn::default()
            },
        );
        if result == SpawnResult::Rejected {
            self.mode.clone().on_character_respawn_failed(self, c, data);
        }
        result
    }
    pub(crate) fn respawn_failed(&mut self, c: CardRef, data: usize) {
        self.running_game().players.shared[data].last_reason = None;
        self.recycle_card(c);
    }
    /// Startup (26D9A58) skips hidden entries; scripts (26DB37C/26DBFDC) take the first matching alias.
    pub(crate) fn predefined(&mut self, alias: Option<&str>, spawn: bool) -> bool {
        let run = self.running_game().run.clone();
        let mut placed = false;
        for token in [false, true] {
            for (i, d) in run
                .squad
                .iter()
                .enumerate()
                .filter(|(_, d)| d.is_token() == token)
            {
                let Some(p) = &d.placed else { continue };
                if let Some(alias) = alias {
                    let key = if p.alias.is_empty() {
                        &d.member.character
                    } else {
                        &p.alias
                    };
                    if key == alias {
                        return self.place_predefined(i, spawn);
                    }
                } else if !p.hidden {
                    placed |= self.place_predefined(i, spawn);
                }
            }
        }
        placed
    }
    fn place_predefined(&mut self, index: usize, spawn: bool) -> bool {
        let run = self.running_game().run.clone();
        let d = &run.squad[index];
        let p = d.placed.as_ref().unwrap();
        if !self.on_map(p.tile) || p.direction > 3 {
            return false;
        }
        if !spawn {
            if let Some(id) = self.bottom(p.tile).filter(|&id| {
                self.character(id).predefined
                    && self.character_data(id).member.character == d.member.character
            }) {
                self.finish_me(id, Reason::Other);
            }
            return true;
        }
        let key = (p.tile.row, p.tile.col);
        let stack = self
            .running_game()
            .slots
            .get(&key)
            .cloned()
            .unwrap_or_default();
        for ptr in stack {
            if let Some(id) = ptr.lock(self).filter(|&id| self.unfinished(id)) {
                self.finish_me(id, Reason::Other);
            }
        }
        let Some(id) = self.create_runtime_instance(index, p.tile, p.direction, d.side, true, true)
        else {
            return false;
        };
        if let Some(c) = self.related_card(id, true) {
            self.card_mut(c).host_present = true;
        }
        self.mode.clone().on_predefined_character_located(self, id);
        true
    }
    /// 26DEFF4 / 26DE794 do not draw, charge or borrow an unrelated card.
    pub(crate) fn create_runtime_instance(
        &mut self,
        data: usize,
        tile: Grid,
        direction: u8,
        side: Side,
        force: bool,
        preset: bool,
    ) -> Option<Id> {
        if !self.on_map(tile) || direction > 3 {
            return None;
        }
        let d = &self.game()?.run.squad[data];
        if !force && !self.can_overlap(tile, d, &d.deployment, false) {
            return None;
        }
        let id = self.build_at(Build {
            data,
            side,
            tile,
            direction,
            volume: 0,
            price: 0,
            dummy: false,
            preset,
        });
        if !self.locate_character(id, false, false) {
            self.release_dummy(id);
            return None;
        }
        Some(id)
    }
    pub(super) fn make_dummy(&mut self, c: CardRef) -> Id {
        let data = self.card(c).data;
        let price = self.card_data(c).panel.int(Attribute::Cost);
        self.build_at(Build {
            data,
            side: c.side,
            tile: Grid { row: 0, col: 0 },
            direction: 3,
            volume: 0,
            price,
            dummy: true,
            preset: false,
        })
    }
    pub(super) fn release_dummy(&mut self, id: Id) {
        self.detach_talents(id, true);
        self.detach_talents(id, false);
        self.drop_casts(id);
        self.common_recycle(id);
        self.pool_character(id);
    }
    pub(crate) fn pool_character(&mut self, id: Id) {
        let kept = self.unit(id).kept();
        let key = self.character_data(id).member.character.clone();
        self.running_game()
            .character_pool
            .entry(key)
            .or_default()
            .push((id, kept));
    }
    /// _BuildAtInternal 2B5ED40. A per-instance raw panel prevents leaking the temporary cost.
    fn build_at(&mut self, b: Build) -> Id {
        let run = Arc::clone(&self.running_game().run);
        let d = &run.squad[b.data];
        let spare = self
            .running_game()
            .character_pool
            .get_mut(&d.member.character)
            .and_then(Vec::pop);
        let id = self.allocate(b.side, spare.as_ref().map(|s| s.0));
        let kept = spare.map(|s| s.1).unwrap_or_default();
        let uid = self.instance_uid(id);
        if !b.dummy {
            self.record(Event::Allocate { uid });
        }
        let mut panel = d.panel;
        panel.set(Attribute::Cost, Fp::from(b.price));
        let side = d.token.as_ref().map_or(BattleSide::Ally, |t| t.side);
        let mut unit = self.new_unit(id, d.class.clone(), panel, side, d.combat.clone(), kept);
        unit.attributes.flags = Flags::new(&d.immunities);
        unit.talents = d.talents.iter().cloned().map(TalentInstance::new).collect();
        unit.direction = b.direction;
        unit.fixed = d.deployment.fixed;
        if let Some(skill) = &d.skill {
            unit.start_sp(&skill.config);
        }
        let ground = b.dummy || !self.tile(b.tile).highland;
        let now = self.fixed_play_time();
        self.place_character(
            id,
            Character {
                unit,
                data: b.data,
                card_uid: if b.dummy || b.preset {
                    0
                } else {
                    d.member.card
                },
                deploy_cost: b.price,
                occupied: vec![],
                refund: d.refund,
                raise_refund_cap: false,
                category: d.token.as_ref().map_or(1, |t| t.category),
                first_rally: false,
                stock: 0,
                hit_tiles: vec![],
                sp_group: None,
                volume: b.volume,
                manual: false,
                free: false,
                predefined: b.preset,
                built_at: now,
                built_hatred: Fp::default(),
                tile: b.tile,
                born_remaining: Fp::default(),
                born_override: d.deployment.override_born,
                blocked: vec![],
                search: PeriodicTicker::new(3),
                blocks: ground.then_some(if side == BattleSide::Enemy {
                    BattleSide::Ally
                } else {
                    BattleSide::Enemy
                }),
                height: if ground { 0. } else { run.highland },
                skill: d.skill.clone(),
            },
        );
        let preset = self.trace().map(|_| d.member.character.clone());
        self.init(id, b.dummy, preset);
        if !b.dummy {
            let shared = &mut self.running_game().players.shared[b.data];
            shared.build_count += 1;
            shared.origin.get_or_insert(b.tile);
            if self.fixed_frame_cnt() != 0 {
                self.build_count += 1;
            }
            self.update_hatred(id);
        }
        id
    }
    pub(crate) fn update_hatred(&mut self, id: Id) {
        let count = self.build_count;
        let ch = self.character_mut(id);
        ch.built_hatred = Character::built_hatred(count, ch.built_at);
    }
    fn register_on(&mut self, at: Grid, id: Id) {
        let ptr = ObjectPtr::new(self, id);
        let key = (at.row, at.col);
        let old = self
            .running_game()
            .slots
            .get(&key)
            .cloned()
            .unwrap_or_default();
        for p in old {
            if let Some(other) = p.lock(self).filter(|&i| self.unfinished(i)) {
                self.raise(
                    BuffEvent::OwnerOverlapped,
                    other,
                    Layer {
                        target: Some(ptr),
                        ..Layer::default()
                    },
                );
            }
        }
        let priority = self.character_data(id).deployment.overlap.priority;
        let index = self.game().unwrap().slots.get(&key).map_or(0, |v| {
            v.iter()
                .take_while(|p| {
                    p.lock(self).is_none_or(|i| {
                        self.character_data(i).deployment.overlap.priority <= priority
                    })
                })
                .count()
        });
        self.running_game()
            .slots
            .entry(key)
            .or_default()
            .insert(index, ptr);
        self.character_mut(id).occupied.push(at);
        self.mode.clone().tile_change(self, id, at, true);
    }
    pub(crate) fn leave_character_tiles(&mut self, id: Id) {
        let ptr = ObjectPtr::new(self, id);
        for at in std::mem::take(&mut self.character_mut(id).occupied) {
            self.mode.clone().tile_change(self, id, at, false);
            if let Some(v) = self.running_game().slots.get_mut(&(at.row, at.col)) {
                v.retain(|p| *p != ptr);
            }
        }
    }
    pub(crate) fn common_locate_on_tile(&mut self, id: Id, manual: bool, free: bool) -> bool {
        let at = self.character(id).tile;
        self.register_on(at, id);
        self.bear_character(id, manual, free);
        true
    }
    pub(crate) fn locate_footprint(&mut self, id: Id, manual: bool, free: bool) -> bool {
        let ch = self.character(id);
        let Some(key) = self.character_data(id).deployment.extra_range.as_deref() else {
            return self.common_locate_on_tile(id, manual, free);
        };
        let cells = self.footprint(key, ch.tile, ch.unit.direction);
        for at in cells {
            if self.on_map(at) {
                self.register_on(at, id);
            }
        }
        self.bear_character(id, manual, free);
        true
    }
    fn bear_character(&mut self, id: Id, manual: bool, free: bool) {
        let ch = self.character_mut(id);
        ch.manual = manual;
        ch.free = free;
        let at = ch.tile;
        if (at.row, at.col) != (0, 0) && self.tile(at).conditions == 16 {
            return;
        }
        self.born(id, Self::bear_unit);
    }
    fn locate_character(&mut self, id: Id, manual: bool, free: bool) -> bool {
        let at = self.character(id).tile;
        if let Some(old) = self.bottom(at) {
            self.raise(
                BuffEvent::EntityWillOverlap,
                old,
                Layer {
                    target: Some(ObjectPtr::new(self, id)),
                    ..Layer::default()
                },
            );
            if !self.tile_allows_overlap(at, manual) {
                return false;
            }
        }
        self.locate_on_tile(id, manual, free)
    }
    pub(crate) fn grant_deck_buffs(&mut self, id: Id, switching: bool) {
        let Some(c) = self.card_of(id) else {
            return;
        };
        let special = self.card(c).advance & 1 != 0;
        for Grant {
            given,
            ignore_special,
            on_switch,
            ..
        } in self.card(c).grants.clone()
        {
            if special && ignore_special || switching && !on_switch {
                continue;
            }
            self.new_buff(id, Some(id), &given, None);
        }
    }
    pub(crate) fn spawn_card(
        &mut self,
        c: CardRef,
        at: Grid,
        direction: u8,
        p: Spawn,
    ) -> SpawnResult {
        if !self.on_map(at) || !p.force && !self.can_deploy(c, at, p) {
            return SpawnResult::Rejected;
        }
        let price = self.card_cost(c);
        let card = self.card(c);
        if !p.free {
            let player = self.game().unwrap().player(c.side);
            if p.strict && (self.max_deployed(c) || !self.available_card(c))
                || player.cost - price < player.min_cost
                || card.stock == 0
            {
                return SpawnResult::Rejected;
            }
        }
        let d = self.card_data(c);
        if d.is_token() && !p.ignore_host && !card.host_present {
            return SpawnResult::Rejected;
        }
        if self.bottom(at).is_some_and(|id| self.alive_or_dying(id))
            && !self.can_overlap(at, d, &card.condition, p.manual)
        {
            return SpawnResult::Rejected;
        }
        let b = Build {
            data: card.data,
            side: c.side,
            tile: at,
            direction,
            volume: card.condition.occupy,
            price,
            dummy: false,
            preset: false,
        };
        let id = self.build_at(b);
        // 2787858: the operation has succeeded already, even if LocateCharacter fails now.
        if !self.locate_character(id, p.manual, p.free) {
            self.release_dummy(id);
            self.post_delta(c, None, 0, true);
            return SpawnResult::Succeeded(None);
        }
        self.record(Event::Deploy {
            uid: self.instance_uid(id),
            card: self.character(id).card_uid,
            row: at.row,
            col: at.col,
            direction: self.unit(id).direction,
        });
        self.mode.clone().on_card_spawned(self, id);
        if self.card_data(c).is_token() && !self.card(c).ignore_limit {
            self.card_mut(c).deployed += 1;
        }
        if !p.free {
            self.modify_cost(Some(id), -self.card_cost(c));
        }
        if self.alive_or_dying(id) {
            self.draw(c, p.free, p.force_reduce, !p.dont_update);
        }
        self.consume_card_buffs(c);
        self.mode.clone().on_card_list_changed(self, c.side);
        SpawnResult::Succeeded(Some(id))
    }
    /// 2788A3C. The guard checks the balance before the delta, not the result of the debit.
    pub(crate) fn post_delta(
        &mut self,
        c: CardRef,
        source: Option<Id>,
        pending: i32,
        guard: bool,
    ) -> i32 {
        let card = self.card(c);
        let mut amount = card.post_delta;
        if amount == 0 {
            return 0;
        }
        if amount < 0 {
            let p = self.game().unwrap().player(c.side);
            let v = (p.cost - pending).max(p.min_cost);
            if guard && v <= 0 {
                return 0;
            }
            if card.post_min != i32::MIN && card.post_min < v {
                amount = amount.max(card.post_min - v);
            }
        }
        self.modify_cost_on(c.side, source, amount, 0x200000);
        amount
    }
    pub(crate) fn ordinary_withdraw(
        &mut self,
        id: Id,
        dead: bool,
        force: bool,
        manual: bool,
    ) -> bool {
        if !self.unfinished(id) || !force && !self.withdrawable(id) {
            return false;
        }
        if !self.character_data(id).is_token() {
            self.refund(id);
        }
        self.finish_me(
            id,
            if dead {
                Reason::DeadlikeWithdraw
            } else if manual {
                Reason::Withdraw
            } else {
                Reason::SilentWithdraw
            },
        );
        true
    }
    pub(crate) fn refund(&mut self, id: Id) {
        let d = self.character_data(id);
        let ch = self.character(id);
        let mut cap = (d.panel.int(Attribute::Cost) as f32 * d.deployment.refund_cap).ceil() as i32;
        if ch.raise_refund_cap {
            cap = cap.max(ch.deploy_cost);
        }
        let value = (ch.unit.int(Attribute::Cost) as f32 * ch.refund).floor() as i32;
        self.modify_cost(Some(id), value.min(cap));
    }
    pub(crate) fn character_finished(&mut self, id: Id, reason: Reason) {
        let data = self.character(id).data;
        let shared = &mut self.running_game().players.shared[data];
        shared.last_reason = Some(reason);
        if reason != Reason::MoveLikeRespawnSelf {
            shared.origin = None;
        }
    }
    pub(crate) fn return_character_card(&mut self, id: Id, reason: Reason) {
        if !reason.returns_card() {
            return;
        }
        if let Some(c) = self.card_of(id) {
            self.recycle_card(c);
        }
        let data = self.character_data(id);
        if self.character(id).predefined && !data.is_token() {
            if let Some(c) = self.related_card(id, true) {
                self.recycle_card(c);
            }
        }
    }
}
