//! Building is separate from finding a card, checking an operation and charging the player.
use super::{BattleController, Fp, InstanceId as Id, PlayerSide as Side, Reason, deck::CardRef};
use crate::engine::{BuffEvent, ObjectPtr, context::Layer};
use crate::entity::{
    Attribute, BattleSide, BlockManager, Character, Flags, TalentInstance,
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
    /// dontUpdateState, for a free one only: its card stays as it is (2788490).
    pub keep_state: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnResult {
    Rejected,
    Succeeded(Option<Id>),
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Direct {
    pub force: bool,
    pub check_build: bool,
    pub preset: bool,
    pub skip_preprocess: bool,
    pub allegiance: Option<BattleSide>,
}
struct BuildCheck<'a> {
    data: usize,
    side: Side,
    condition: &'a Deployment,
    manual: bool,
    ignore_type: bool,
    direction: u8,
}
struct Build {
    data: usize,
    side: Side,
    tile: Grid,
    direction: u8,
    price: i32,
    dummy: bool,
    preset: bool,
}
impl BattleController {
    /// A valid pointer need not identify a live unit (2996D04).
    pub(crate) fn tile_board(&self, at: Grid) -> Option<&crate::engine::Blackboard> {
        self.on_map(at).then(|| &self.tile(at).board)
    }
    pub(crate) fn occupants(&self, at: Grid) -> impl Iterator<Item = Id> + '_ {
        self.game()
            .unwrap()
            .slots
            .get(&(at.row, at.col))
            .into_iter()
            .flatten()
            .filter_map(|p| p.lock(self))
    }
    pub(crate) fn bottom(&self, at: Grid) -> Option<Id> {
        self.game()?
            .slots
            .get(&(at.row, at.col))?
            .iter()
            .find_map(|p| p.lock(self))
    }
    pub(crate) fn first_character(&self, uid: u32) -> Option<Id> {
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
    /// FetchTokenOrHost (2B507F4) enumerates tokens only. FetchHost is a separate lookup.
    pub(crate) fn token_or_host(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        self.tokens(id)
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
        self.verify_overlap(bottom, at, d, manual)
    }
    fn verify_overlap(&self, bottom: Id, at: Grid, d: &CharacterData, manual: bool) -> bool {
        let target = self.character_data(bottom);
        let linked = target.linked == d.member.card || d.linked == self.character(bottom).card_uid;
        self.character(bottom).build_condition.overlap.accepts(
            &d.member.character,
            d.member.card,
            d.profession,
            linked,
        ) && self.tile_allows_overlap(at, manual)
    }
    fn tile_allows_overlap(&self, at: Grid, manual: bool) -> bool {
        let tile = self.tile(at);
        tile.overlap && (manual || !tile.manual_overlap)
    }
    /// SkillProgressHooker 2A600BC / 2A60244 looks up the reset behaviour on the root tile.
    pub(crate) fn exclude_from_tile_reset(&mut self, id: Id, add: bool) {
        if let Some(at) = self.root_tile(id) {
            self.tile_parts(at, |p, b| p.exclude_from_reset(b, at, id, add));
        }
    }
    fn extra_checks(&self, at: Grid, source: Option<(Side, usize)>) -> bool {
        self.checkers(at).iter().all(|h| h.allows(self, at, source))
    }
    pub(crate) fn located_buildable(&self, at: Grid, id: Id) -> bool {
        let c = self.character(id);
        self.check_placement(
            at,
            &BuildCheck {
                data: c.data,
                side: c.unit.player_side,
                condition: &c.build_condition,
                manual: false,
                ignore_type: false,
                direction: c.unit.direction,
            },
            false,
        )
    }
    pub(crate) fn extra_buildable(&self, at: Grid, card: Option<CardRef>) -> bool {
        self.extra_checks(at, card.map(|c| (c.side, self.card(c).data)))
    }
    // 2BF003C: only marked, still allocated projectiles of this card grant the exception.
    fn projectile_allows(&self, at: Grid, side: Side, uid: u32) -> bool {
        let Some(c) = self.find_card(side, uid) else {
            return false;
        };
        self.card(c)
            .managed
            .iter()
            .rev()
            .filter_map(|p| p.lock(self))
            .any(|id| {
                let shot = self.shot(id);
                let bb = self.board(Some(&shot.payload.board));
                if bb.truth("ignore_build_type_target") != Some(true) {
                    return false;
                }
                let key = bb.text("ignore_build_type_target_range").unwrap_or("0-1");
                let dir = bb.int("ignore_build_type_target_dir").unwrap_or(0);
                let [x, y, _] = shot.position;
                let origin = Grid::from_vector_position(x, y);
                (0..4).contains(&dir)
                    && self.game().unwrap().run.ranges.contains_key(key)
                    && self.footprint(key, origin, dir as u8).contains(&at)
            })
    }
    fn check_cell(&self, at: Grid, check: &BuildCheck<'_>, ignore_advanced: bool) -> bool {
        if !self.on_map(at) {
            return false;
        }
        let BuildCheck {
            data,
            side,
            condition: q,
            manual,
            ignore_type,
            direction,
        } = *check;
        let game = self.game().unwrap();
        let d = &game.run.squad[data];
        // 2BEF680: game-mode limits apply to placement, not to TileSelector.Verify (2B2D584).
        let source = Some((side, data));
        if !self.mode.extra_buildable(self, at, source)
            || !self.extra_checks(at, source)
            || manual && self.mode.blocks_manual(self, at)
        {
            return false;
        }
        let tile = self.tile(at);
        let mask = if manual {
            q.manual_type.unwrap_or(q.buildable)
        } else {
            q.buildable
        };
        let shared = &game.players.shared[data].board;
        let ignore = ignore_type
            || shared.truth("ignore_build_type_by_project") == Some(true)
                && self.projectile_allows(at, side, d.member.card);
        if tile.kinds & q.ignore_types == 0
            && tile.buildable & mask == 0
            && !(ignore && tile.buildable != 0)
            && shared.truth("allow_build_type_include_none_by_ability") != Some(true)
            && !(tile.buildable == 0 && self.mode.allow_none_buildable_type(self, at))
        {
            return false;
        }
        if !ignore_advanced && tile.conditions & !q.advanced != 0 {
            return false;
        }
        if side != Side::Default
            && tile.players != 0
            && (tile.players == 255 || tile.players & (1 << side as i32) == 0)
        {
            return false;
        }
        if !self
            .mode
            .check_occupation(self, at, direction, manual, (side, d.member.card))
            .unwrap_or_else(|| self.can_overlap(at, d, q, manual))
        {
            return false;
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
            let Some(host) = self.first_character(d.linked) else {
                return false;
            };
            if !self.attack_contains(host, at.center(), false) {
                return false;
            }
        }
        if q.tile_key
            .as_deref()
            .is_some_and(|k| k != tile.key.as_ref())
        {
            return false;
        }
        let allowed = q
            .conditions
            .iter()
            .all(|gate| gate.allows(self, d, at, direction, manual));
        if !allowed || q.dynamic_mask & 3 == 0 {
            return allowed;
        }
        let group = if q.dynamic_mask & 1 != 0 { 1 } else { 2 };
        if !self
            .mode
            .dynamic_buildable(self, group, at, direction, manual)
        {
            return false;
        }
        let Some(c) = self.find_card(side, d.member.card) else {
            return true;
        };
        // 2791168: unlike the global group, no card delegate short-circuits the next.
        let mut valid = true;
        for buff in &self.card(c).buffs {
            if let Some(test) = buff.checker.filter(|_| {
                buff.board.int("dynamic_build_condition_mask").unwrap_or(0) & group != 0
            }) {
                valid &= test(self, c, at);
            }
        }
        valid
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
        let card = self.card(c);
        self.check_placement(
            at,
            &BuildCheck {
                data: card.data,
                side: c.side,
                condition: &card.condition,
                manual: p.manual,
                ignore_type,
                direction,
            },
            p.ignore_advanced,
        )
    }
    fn check_placement(&self, at: Grid, check: &BuildCheck<'_>, ignore_advanced: bool) -> bool {
        if check.direction > 3 {
            return false;
        }
        if let Some(range) = &check.condition.extra_range {
            if !self.game().unwrap().run.ranges.contains_key(range) {
                return false;
            }
            for cell in self.footprint(range, at, check.direction) {
                if cell != at && !self.check_cell(cell, check, false) {
                    return false;
                }
            }
        }
        self.check_cell(at, check, ignore_advanced)
    }
    // 2996D04 asks the live bottom's build condition, not the incoming card's try-overlap switch.
    pub(crate) fn accepts_build(&self, at: Grid, d: &CharacterData, manual: bool) -> bool {
        self.bottom(at)
            .filter(|&id| self.alive_or_dying(id))
            .is_none_or(|id| self.can_overlap(at, d, &self.character(id).build_condition, manual))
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
        // 26DB694 draws the host id at placement, after every token card.
        Arc::make_mut(&mut self.running_game().run).number_preset(index);
        self.preprocess_instance(index, d.side);
        if self.game().unwrap().run.squad[index].excluded
            || self.mode.clone().exclude_predefined(self, index)
        {
            return true;
        }
        let Some(id) = self.create_runtime_instance(
            index,
            p.tile,
            p.direction,
            d.side,
            Direct {
                force: true,
                preset: true,
                skip_preprocess: true,
                ..Default::default()
            },
        ) else {
            return false;
        };
        if let Some(c) = self.related_card(id, true) {
            self.card_mut(c).host_present = true;
        }
        self.mode.clone().on_predefined_character_located(self, id);
        true
    }
    /// Tile.ClearCharacterIfExists 2997B1C.
    pub(crate) fn clear_characters(&mut self, tile: Grid) {
        if let Some(id) = self.bottom(tile).filter(|&id| self.alive(id)) {
            self.finish_me(id, Reason::Other);
        }
        let slots = &self.running_game().slots;
        let stack = slots.get(&(tile.row, tile.col)).cloned();
        for ptr in stack.unwrap_or_default() {
            if let Some(id) = ptr.lock(self).filter(|&id| self.unfinished(id)) {
                self.finish_me(id, Reason::Other);
            }
        }
    }
    fn preprocess_instance(&mut self, data: usize, side: Side) {
        if !self.stage().rules.preprocess_placed() && !self.mode.need_preprocess_predefined() {
            return;
        }
        let price = self.running_game().run.squad[data]
            .panel
            .int(Attribute::Cost);
        let id = self.build_at(Build {
            data,
            side,
            tile: Grid { row: 0, col: 0 },
            direction: 3,
            price,
            dummy: true,
            preset: true,
        });
        self.mode.clone().preprocess_character_card(self, id);
        self.release_dummy(id);
    }
    /// 26DEFF4 / 26DE794 do not draw, charge or borrow an unrelated card.
    pub(crate) fn create_runtime_instance(
        &mut self,
        data: usize,
        tile: Grid,
        direction: u8,
        side: Side,
        options: Direct,
    ) -> Option<Id> {
        if !self.on_map(tile) || direction > 3 {
            return None;
        }
        if !options.skip_preprocess {
            self.preprocess_instance(data, side);
        }
        let spec = Build {
            data,
            side,
            tile,
            direction,
            price: 0,
            dummy: false,
            preset: options.preset,
        };
        let id = self.allocate_character(&spec);
        let game = self.game().unwrap();
        let d = &game.run.squad[data];
        if !options.force
            && (!self.accepts_build(tile, d, false)
                || options.check_build
                    && !self.check_placement(
                        tile,
                        &BuildCheck {
                            data,
                            side: game.players.current,
                            condition: &d.deployment,
                            manual: false,
                            ignore_type: false,
                            direction,
                        },
                        false,
                    ))
        {
            self.recycle_unit(id);
            return None;
        }
        // GiantBoss._DoBorn 2BA34B4 supplies the boss's side before BuildAsRuntimeInst.
        if let Some(allegiance) = options.allegiance {
            self.unit_mut(id).side = allegiance;
        }
        // 26DB8A4–8D8: the old occupant leaves before BuildAsPredefined.
        if options.preset {
            self.clear_characters(tile);
        } else {
            // CreateRuntimeInst 26DEA24, before BuildAsRuntimeInst.
            self.character_mut(id).volume = 0;
        }
        self.init_build(id, spec);
        if !self.locate_character(id, false, false) {
            self.detach_unplaced(id);
            self.recycle_unit(id);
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
            price,
            dummy: true,
            preset: false,
        })
    }
    fn detach_unplaced(&mut self, id: Id) {
        self.detach_talents(id, true);
        self.detach_talents(id, false);
        self.drop_casts(id);
    }
    pub(super) fn release_dummy(&mut self, id: Id) {
        let old = ObjectPtr::new(self, id);
        self.record(Event::CharRecycle {
            uid: self.instance_uid(id),
        });
        self.detach_unplaced(id);
        self.common_recycle(id);
        self.pool_character(id);
        self.recycle_colliders(id, old);
    }
    pub(crate) fn pool_character(&mut self, id: Id) {
        let kept = self.unit(id).kept(self.ability_position(id));
        let key = self.character_data(id).member.character.clone();
        self.running_game()
            .character_pool
            .entry(key)
            .or_default()
            .push((id, kept));
    }
    /// _BuildAtInternal 2B5ED40. A per-instance raw panel prevents leaking the temporary cost.
    fn build_at(&mut self, b: Build) -> Id {
        let id = self.allocate_character(&b);
        self.init_build(id, b);
        id
    }
    fn allocate_character(&mut self, b: &Build) -> Id {
        let run = Arc::clone(&self.running_game().run);
        let d = &run.squad[b.data];
        let spare = self
            .running_game()
            .character_pool
            .get_mut(&d.member.character)
            .and_then(Vec::pop);
        let id = self.allocate(b.side, spare.as_ref().map(|s| s.0), d.name);
        let kept = spare.map(|s| s.1).unwrap_or_default();
        let mut panel = d.panel;
        panel.set(Attribute::Cost, Fp::from(b.price));
        let side = d.token.as_ref().map_or(BattleSide::Ally, |t| t.side);
        let mut unit = self.new_unit(id, d.class.clone(), panel, side, d.combat.clone(), kept);
        unit.attributes.flags = Flags::new(&d.immunities);
        unit.talents = d.talents.iter().cloned().map(TalentInstance::new).collect();
        unit.direction = b.direction;
        unit.fixed = d.deployment.fixed;
        let (mode, any) = d.block;
        // blockSideMask 2B5C8C8, whatever side it is on itself.
        unit.block = BlockManager::new(BattleSide::Enemy.bit(), mode, any);
        if let Some(skill) = &d.skill {
            unit.start_sp(&skill.config);
        }
        let now = self.fixed_play_time();
        self.place_character(
            id,
            Character {
                unit,
                data: b.data,
                card_uid: if b.dummy { 0 } else { d.member.card },
                deploy_cost: b.price,
                post_cost_handled: false,
                occupied: vec![],
                refund: d.refund,
                allow_refund: true,
                motion: Default::default(),
                idle_locks: Default::default(),
                raise_refund_cap: false,
                category: d.token.as_ref().map_or(1, |t| t.category),
                build_condition: d.deployment.clone(),
                deck_grants: vec![],
                advanced_build: 0,
                stock: 0,
                hit_tiles: vec![],
                sp_group: None,
                volume: 1, // Character ctor 2B6FC2C and OnRecycle 2B687D4.
                dont_occupy: false,
                manual: false,
                free: false,
                predefined: b.preset,
                built_at: now,
                built_hatred: Fp::default(),
                tile: b.tile,
                born_remaining: Fp::default(),
                born_override: d.deployment.override_born,
                height: 0.,
                last_tile_height: -1.,
                skill: d.skill.clone(),
            },
        );
        id
    }
    /// _BuildAtInternal 2B5ED40.
    fn init_build(&mut self, id: Id, b: Build) {
        if !b.dummy {
            // 2B5F054: after overlap callbacks, before the new token's placement rewrite.
            self.character_mut(id).height = self.tile(b.tile).locate_height();
            let (x, y) = b.tile.center();
            self.record(Event::Deploy {
                uid: self.instance_uid(id),
                card: self.character(id).card_uid,
                character: self.character_data(id).member.character.clone(),
                position: (x.to_bits(), y.to_bits()),
                direction: b.direction,
            });
        }
        self.init(id, b.dummy);
        if !b.dummy {
            if let Some(c) = self.card_of(id) {
                self.assign_card_data(id, c);
            } else if let Some(rows) = self.character_data(id).assignment.clone() {
                self.assign_dynamic(id, &rows.dynamics);
            }
            let shared = &mut self.running_game().players.shared[b.data];
            shared.build_count += 1;
            shared.origin.get_or_insert(b.tile);
            if self.fixed_frame_cnt() != 0 {
                self.build_count += 1;
            }
            self.update_hatred(id);
        }
    }
    /// 2BC0940: the token is allocated, but has not gone through BuildAt or Born.
    fn apply_overlap(&mut self, id: Id, c: CardRef, at: Grid, direction: u8, p: Spawn) -> bool {
        let Some(bottom) = self.bottom(at) else {
            return false;
        };
        let d = self.card_data(c);
        if !p.manual
            || !d.is_token()
            || d.overlap_buffs.is_empty()
            || !self.check_facing(
                c,
                at,
                direction,
                Spawn {
                    manual: true,
                    ..Default::default()
                },
                false,
            )
        {
            return false;
        }
        let mut board = d.overlap_board.clone();
        if d.deployment.overlap_direction {
            board.put(
                "direction",
                crate::engine::BlackboardValue::Number(direction as f32),
            );
        }
        let board = Arc::new(board);
        let mut added = false;
        for data in d.overlap_buffs.clone().iter() {
            let given = crate::entity::AbilityBuff {
                data: data.clone(),
                board: board.clone(),
            };
            added |= self.new_buff(bottom, Some(id), &given, None).is_some();
        }
        added
    }
    pub(crate) fn update_hatred(&mut self, id: Id) {
        let count = self.build_count;
        let ch = self.character_mut(id);
        ch.built_hatred = Character::built_hatred(count, ch.built_at);
    }
    fn register_on(&mut self, at: Grid, id: Id) {
        self.mode.clone().tile_change(self, id, at, true);
        // 29989D0: entry precedes overlap callbacks and insertion into the build slots.
        self.route_crossing(at, id, true);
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
    }
    pub(crate) fn leave_character_tiles(&mut self, id: Id) {
        let ptr = ObjectPtr::new(self, id);
        let cells = std::mem::take(&mut self.character_mut(id).occupied);
        if self
            .character_data(id)
            .token
            .as_ref()
            .is_some_and(|t| t.rewrite)
        {
            for &at in &cells {
                self.restore_token_tile(id, at);
            }
        }
        for at in cells {
            self.route_crossing(at, id, false);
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
        let Some(key) = ch.build_condition.extra_range.as_deref() else {
            return self.common_locate_on_tile(id, manual, free);
        };
        // 2BAC7E0 rotates the offset along with each grid vector.
        let offset = self.character_data(id).token.as_ref().unwrap().offset;
        let (x, y) = super::turned_up(offset.center(), (4 - ch.unit.direction) % 4);
        let cells = self.footprint(
            key,
            Grid {
                row: ch.tile.row + y as i32,
                col: ch.tile.col + x as i32,
            },
            ch.unit.direction,
        );
        for at in cells {
            if self.on_map(at) {
                if at != self.character(id).tile
                    && self
                        .character_data(id)
                        .token
                        .as_ref()
                        .is_some_and(|t| t.rewrite_all)
                {
                    self.refresh_options_only(at, self.tile(at).conditions, Some(id));
                }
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
    fn will_build(&mut self, id: Id, at: Grid, manual: bool) -> bool {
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
        true
    }
    fn locate_character(&mut self, id: Id, manual: bool, free: bool) -> bool {
        let at = self.character(id).tile;
        self.tile_parts(at, |p, b| p.before_locate(b, at, id, manual));
        // 29985E8: only initial placement skips hidden tiles.
        if self.tile(at).conditions != 16 && !self.apply_token_tile(id, at) {
            return false;
        }
        self.locate_on_tile(id, manual, free)
    }
    pub(crate) fn grant_deck_buffs(&mut self, id: Id, switching: bool) {
        let special = self.character(id).advanced_build & 1 != 0;
        for Grant {
            given,
            ignore_special,
            on_switch,
            ..
        } in self.character(id).deck_grants.clone()
        {
            if special && ignore_special || switching && !on_switch {
                continue;
            }
            // Character._SpawnDeckBuffs 2B6979C passes the grant board but no source or ability.
            self.new_buff(id, None, &given, None);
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
            if !self.available_card(c)
                || p.strict && self.max_deployed(c)
                || player.cost - price < player.min_cost
            {
                return SpawnResult::Rejected;
            }
        }
        let d = self.card_data(c);
        if d.is_token() && !card.host_present {
            return SpawnResult::Rejected;
        }
        if direction > 3 {
            return SpawnResult::Rejected;
        }
        let b = Build {
            data: card.data,
            side: c.side,
            tile: at,
            direction,
            price,
            dummy: false,
            preset: false,
        };
        let id = self.allocate_character(&b);
        if self.apply_overlap(id, c, at, direction, p) {
            self.recycle_unit(id);
            if p.free || self.available_card(c) {
                self.draw(c, p.free);
            }
            self.consume_card_buffs(c);
            self.notify_deck(c.side);
            self.post_delta(c, None, 0, true);
            if let Some(state) = self.card(c).condition.overlap_state {
                self.transition(c, state);
            }
            return SpawnResult::Succeeded(None);
        }
        if !self.accepts_build(at, self.card_data(c), p.manual) {
            self.recycle_unit(id);
            return SpawnResult::Rejected;
        }
        // CreateCharacter 26DE0A0/3B0 asks the tile before BuildAt, unlike direct creation.
        if !self.will_build(id, at, p.manual) {
            self.recycle_unit(id);
            self.post_delta(c, None, 0, true);
            return SpawnResult::Succeeded(None);
        }
        let card = self.card(c);
        let (condition, grants, state) =
            (card.condition.clone(), card.grants.clone(), card.advance);
        let ch = self.character_mut(id);
        ch.dont_occupy = condition.occupy == 0;
        ch.build_condition = condition;
        ch.deck_grants = grants;
        ch.advanced_build = state;
        self.init_build(id, b);
        // 2787858: the operation has succeeded already, even if LocateCharacter fails now.
        if !self.locate_character(id, p.manual, p.free) {
            self.detach_unplaced(id);
            self.recycle_unit(id);
            self.post_delta(c, None, 0, true);
            return SpawnResult::Succeeded(None);
        }
        self.mode.clone().on_card_spawned(self, id);
        if self.card_data(c).is_token() && !self.card(c).ignore_limit {
            self.card_mut(c).deployed += 1;
        }
        if !p.free {
            self.modify_cost(Some(id), -self.card_cost(c));
        }
        if self.alive_or_dying(id) {
            if p.keep_state {
                self.card_drawn(c);
            } else {
                self.draw(c, p.free);
            }
            if let Some(link) = self
                .linked_card(c)
                .filter(|_| !self.card_data(c).is_token())
            {
                self.card_mut(link).host_present = true;
            }
        }
        self.consume_card_buffs(c);
        self.notify_deck(c.side);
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
        let game = self.game().unwrap();
        let mut amount = game.players.deploy_delta;
        let floor = game.players.deploy_min;
        if amount == 0 {
            return 0;
        }
        if amount < 0 {
            let p = self.game().unwrap().player(c.side);
            let v = (p.cost - pending).max(p.min_cost);
            if guard && v <= 0 {
                return 0;
            }
            if floor != i32::MIN && floor < v {
                amount = amount.max(floor - v);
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
        if self.character(id).allow_refund && !self.character_data(id).is_token() {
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
                self.card_mut(c).host_present = false;
                self.notify_deck(c.side);
            }
        }
    }
}
