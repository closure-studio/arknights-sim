//! Act46SideBattleManager (cs 82381): areas of tiles that one trap each sweeps in its direction. An avalanche hurts and
//! pushes the enemies there, and moves each operator by one tile, or tells them that they cannot move.
use super::*;
use crate::engine::{Arg, Forces, Modifier, Reason, SpawnResult};
use crate::entity::Dictionary;
use crate::entity::card::{CardBuff, Lifetime};
use crate::math::{DIRECTIONS, EPS};
use crate::parts::node;
use crate::parts::target::sort;
use crate::stage::map::{FOUR, MotionMode};
use crate::stage::route::RouteData;

/// The key that every node names (316C49C and the others).
const KEY: &str = "env_037_act46side";
/// EntityCategory.DEFAULT
const PLAIN: i32 = 1;
const TOKEN: i32 = 0x80;
const TRAP: i32 = 0x100;

/// HashSet: the last slot that was left is the next one to be taken.
type Set = Dictionary<ObjectPtr, ()>;

struct Rule {
    hosts: Vec<String>,
    enemy_born: String,
    character_born: String,
    enemy_hit: String,
    character_fails: String,
    character_moves: String,
    banned: String,
    unbanned: String,
    blocker_hit: String,
    wave: String,
    force: i32,
    forces: Forces,
    npc: String,
    npc_born: String,
    sp_key: String,
    /// Traps that an operator can stand on, and the modes in which they are no ground.
    grounds: Vec<String>,
    folded: Vec<(String, Vec<i32>)>,
}
#[derive(Clone, Copy, Default)]
struct Cell {
    index: i32,
    state: i32,
    blocked: bool,
}
#[derive(Clone)]
struct Area {
    direction: u8,
    host: ObjectPtr,
    characters: Set,
    enemies: Set,
    blockers: Set,
    /// How many blockers there are on the tile or before it.
    sheltered: Dictionary<Grid, i32>,
}
/// CharacterRebuildState
#[derive(Clone, Copy)]
struct Move {
    to: Grid,
    hp: Fp,
    sp: Fp,
}
#[derive(Clone)]
struct Avalanches {
    rule: Arc<Rule>,
    cells: Dictionary<Grid, Cell>,
    route: Dictionary<i32, Grid>,
    next: i32,
    sp: i32,
    npc: ObjectPtr,
    areas: Dictionary<i32, Area>,
    moves: Dictionary<ObjectPtr, Move>,
}

fn step(at: Grid, direction: u8) -> Grid {
    let (row, col) = FOUR[usize::from(direction)];
    Grid {
        row: at.row + row,
        col: at.col + col,
    }
}
/// HashSet.Remove 6E9F3AC forgets its free slots with its last element.
fn leave(set: &mut Set, who: ObjectPtr) {
    if set.remove(&who).is_some() && set.iter().next().is_none() {
        set.clear();
    }
}
impl Avalanches {
    /// GetAvalancheAreaIndex 2895DBC: from 1, or -1 where no avalanche goes.
    fn index(&self, at: Grid) -> i32 {
        let cell = self.cells.get(&at).filter(|own| own.state >= 1);
        cell.map_or(-1, |own| own.index)
    }
    fn area_at(&self, at: Grid) -> Option<&Area> {
        self.areas.get(&self.index(at))
    }
    fn area_at_mut(&mut self, at: Grid) -> Option<&mut Area> {
        self.areas.get_mut(&self.index(at))
    }
    /// _UpdateProtectedGrids 289A598: the tile and those after it in the direction, as long as the number is the same.
    fn shelter(&mut self, from: Grid) {
        let Some(Cell { index, blocked, .. }) = self.cells.get(&from).copied() else {
            return;
        };
        let Some(area) = self.areas.get_mut(&index).filter(|_| index >= 1) else {
            return;
        };
        let mut at = from;
        while self.cells.get(&at).is_some_and(|own| own.index == index) {
            area.sheltered.ensure(at);
            let count = area.sheltered.get_mut(&at).expect("it was added");
            *count = if blocked {
                *count + 1
            } else {
                (*count - 1).max(0)
            };
            at = step(at, area.direction);
        }
    }
}

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    // 2894588, 2896CF8 and the line around an area only show it.
    let shown = [
        "_tileOnStatus",
        "_tileOffStatus",
        "_edgeLineRendererEffectKey",
        "_disableBlackboardKey",
        "_heightOffset",
        "_lineOffsetToMapCenter",
    ];
    o.ignore(Unused::Battle, &shown);
    for name in ["_addSpEffectKey", "_avalancheFxKeys"] {
        let keys = match name {
            "_avalancheFxKeys" => o.words(name)?,
            _ => o.word(name)?.into_iter().collect(),
        };
        let index = load.p.unit_effects();
        if !keys
            .iter()
            .all(|key| index.is_some_and(|own| own.visual_only(key)))
        {
            return Err(o.reject(name, Data("require purely visual effects")));
        }
    }
    let mut folded = vec![];
    o.each("_specialModeArtificialHighLandTrapIds", &mut |f| {
        folded.push((
            f.word("trapId")?.unwrap_or_default(),
            f.numbers("unbuildableModes")?,
        ));
        Ok(())
    })?;
    let constants = load.data.root.join("excel/gamedata_const.json");
    let forces = node::forces(o.field.log, &constants, "pushForces", "pushForceZeroIndex")?;
    let mut word = |name| -> Result<String> { Ok(o.word(name)?.unwrap_or_default()) };
    let rule = Rule {
        enemy_born: word("_enemyBornStatus")?,
        character_born: word("_characterBornStatus")?,
        enemy_hit: word("_enemyAvalancheStatus")?,
        character_fails: word("_characterAvalancheFailStatus")?,
        character_moves: word("_characterAvalancheSuccessStatus")?,
        banned: word("_trapBannedStatus")?,
        unbanned: word("_trapUnbannedStatus")?,
        blocker_hit: word("_blockerAvalancheStartStatus")?,
        wave: word("_waveWillStartStatus")?,
        npc: word("_npcId")?,
        npc_born: word("_npcBornStatus")?,
        sp_key: word("_charSpKey")?,
        hosts: o.words("_avalancheTrapKeys")?,
        force: o.int("_forceLevel")?,
        forces,
        grounds: o.words("_artificialHighLandTrapIds")?,
        folded,
    };
    Ok(Arc::new(Slopes(Arc::new(rule))))
}
struct Slopes(Arc<Rule>);
impl Manager for Slopes {}
impl Component for Slopes {
    /// 2893D50. 2895178 reads the map with the first birth, before which nothing changes the boards of the tiles.
    fn init(&self, b: &mut B, me: Part) {
        let mut own = Avalanches {
            rule: self.0.clone(),
            cells: Dictionary::default(),
            route: Dictionary::default(),
            next: 0,
            sp: b.board(b.env_board(KEY)).int(&self.0.sp_key).unwrap_or(1),
            npc: ObjectPtr::NULL,
            areas: Dictionary::default(),
            moves: Dictionary::default(),
        };
        for at in b.all_tiles() {
            let board = &b.tile(at).board;
            if let Some(index) = board.int("check_point_index").filter(|&index| index >= 0) {
                own.route.set(index, at);
            }
            let mut cell = Cell {
                state: -1,
                ..Cell::default()
            };
            if let Some(index) = board.int("avalanche_index").filter(|&index| index >= 1) {
                cell.index = index;
                cell.state = board.int("avalanche_state").unwrap_or(0);
            }
            own.cells.set(at, cell);
        }
        b.env_state(me).add(own);
        // 2894EA4
        let born = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let Some(id) = id.filter(|&id| b.alive(id)) else {
                return;
            };
            if b.is_enemy(id) {
                b.enemy_comes(id);
            } else {
                b.character_comes(id);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
        // 2895EA8
        let gone = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let Some(id) = id else { return };
            let (at, who, enemy) = (b.grid(id), ObjectPtr::new(b, id), b.is_enemy(id));
            if let Some(area) = b.avalanches().and_then(|own| own.area_at_mut(at)) {
                let set = if enemy {
                    &mut area.enemies
                } else {
                    &mut area.characters
                };
                leave(set, who);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitFinish, Arc::new(gone));
        // 28947A0
        let wave = |b: &mut B, _: (Option<Id>, Arg)| {
            let Some(own) = b.avalanches() else { return };
            let (rule, npc) = (own.rule.clone(), own.npc);
            if let Some(npc) = npc.lock(b) {
                b.trigger_env(KEY, &rule.wave, Some(npc));
            }
        };
        b.env_listen(me.uid, BattleEvent::WaveWillStart, Arc::new(wave));
    }
}

impl B {
    fn avalanches(&mut self) -> Option<&mut Avalanches> {
        self.manager_state(KEY)
    }
    fn slopes(&self) -> Option<&Avalanches> {
        self.env(KEY)?.find()
    }
    /// The number of the area that `at` is in, or -1. None is without the manager.
    pub(crate) fn avalanche_index(&self, at: Grid) -> Option<i32> {
        Some(self.slopes()?.index(at))
    }
    pub(crate) fn has_avalanche_area(&self, at: Grid) -> bool {
        self.slopes().is_some_and(|own| own.area_at(at).is_some())
    }
    fn is_operator(&self, id: Id) -> bool {
        self.profession(id) & 0x27f != 0
    }
    /// _OnAvalancheTrapBorn 28954A0 and _OnCharacterBorn 2895A00
    fn character_comes(&mut self, id: Id) {
        let trap = self.profession(id) & TRAP != 0;
        let (at, direction) = (self.character(id).tile, self.unit(id).direction);
        let (here, who) = (self.grid(id), ObjectPtr::new(self, id));
        let key = self.character_data(id).member.character.clone();
        let operator = self.is_operator(id);
        let moved = self.shared(id).last_reason == Some(Reason::MoveLikeRespawnExternal);
        let Some(own) = self.avalanches() else { return };
        let rule = own.rule.clone();
        if trap && rule.hosts.contains(&key) {
            let index = own.cells.get(&at).map_or(0, |cell| cell.index);
            // 2895868 is Dictionary.Add, and no shipped level has two of them in an area.
            assert!(
                own.areas.get(&index).is_none(),
                "avalanche area {index} has a second trap {key}"
            );
            let area = Area {
                direction,
                host: who,
                characters: Set::default(),
                enemies: Set::default(),
                blockers: Set::default(),
                sheltered: Dictionary::default(),
            };
            return own.areas.set(index, area);
        }
        let Some(area) = own.area_at_mut(here) else {
            return;
        };
        area.characters.set(who, ());
        if operator && !moved {
            self.trigger_env(KEY, &rule.character_born, Some(id));
        }
    }
    /// 2895BB8
    fn enemy_comes(&mut self, id: Id) {
        let Some(rule) = self.avalanches().map(|own| own.rule.clone()) else {
            return;
        };
        if self.unit_key(id) == rule.npc {
            self.trigger_env(KEY, &rule.npc_born, Some(id));
            let npc = ObjectPtr::new(self, id);
            if let Some(own) = self.avalanches() {
                own.npc = npc;
            }
        }
        self.trigger_env(KEY, &rule.enemy_born, Some(id));
    }
    /// OnEnemyInteractWithAvalancheArea 2896D7C: whoever comes in gives the trap as much SP as they weigh.
    pub(crate) fn cross_avalanche(&mut self, id: Id, enters: bool, index: i32) {
        if index < 1 || !self.alive(id) || self.root_tile(id).is_none() {
            return;
        }
        let who = ObjectPtr::new(self, id);
        let area = self.avalanches().and_then(|own| own.areas.get_mut(&index));
        let Some(area) = area else { return };
        if !enters {
            return leave(&mut area.enemies, who);
        }
        area.enemies.set(who, ());
        let host = area.host.lock(self);
        let mass = self.unit(id).mass_level();
        if let Some(host) = host.filter(|_| mass >= 1) {
            if self.enemy(id).data.motion != MotionMode::Fly {
                self.charge_avalanche(host, mass);
            }
        }
    }
    /// The effect of it is only seen. False is without a modifier that counts.
    fn charge_avalanche(&mut self, host: Id, sp: i32) -> Option<bool> {
        if !self.has_skill(host) || self.skill_affecting(host) {
            return None;
        }
        let ptr = ObjectPtr::new(self, host);
        let mut more = Modifier::sp(Fp::from(sp), Some(ptr), ptr);
        Some(self.apply_modifier(host, &mut more, false))
    }
    /// AddAreaSp 289AB48. Less than 0 is `_charSpKey` of the environment.
    pub(crate) fn charge_avalanche_at(&mut self, at: Grid, sp: i32) -> bool {
        let Some(own) = self.slopes() else {
            return false;
        };
        let sp = if sp < 0 { own.sp } else { sp };
        let host = own.area_at(at).map(|own| own.host);
        let Some(host) = host.and_then(|host| host.lock(self)) else {
            return false;
        };
        self.charge_avalanche(host, sp).unwrap_or(true)
    }
    /// BanAreaSkill 289AE60
    pub(crate) fn ban_avalanche(&mut self, at: Grid, ban: bool) -> bool {
        let Some(own) = self.slopes() else {
            return false;
        };
        let rule = own.rule.clone();
        let host = own.area_at(at).map(|own| own.host);
        let Some(host) = host.and_then(|host| host.lock(self)) else {
            return false;
        };
        let name = if ban { &rule.banned } else { &rule.unbanned };
        self.trigger_env(KEY, name, Some(host));
        true
    }
    /// OnBlockChanged 289A3CC
    pub(crate) fn block_avalanche(&mut self, id: Id, on: bool) {
        let (at, who) = (self.grid(id), ObjectPtr::new(self, id));
        let Some(own) = self.avalanches() else { return };
        let Some(area) = own.area_at_mut(at) else {
            return;
        };
        if on {
            area.blockers.set(who, ());
        } else {
            leave(&mut area.blockers, who);
        }
        own.cells.get_mut(&at).expect("it has an area").blocked = on;
        own.shelter(at);
    }
    /// TryGetRebuiltNpcRoute 289A934: to stay on the next point of the map.
    pub(crate) fn lead_avalanche_npc(&mut self, id: Id) -> bool {
        let Some(own) = self.avalanches() else {
            return false;
        };
        let Some(&at) = own.route.get(&own.next) else {
            return false;
        };
        own.next += 1;
        let route = self.runtime_extra_route(at, RouteData::new(MotionMode::Walk, at, at));
        self.try_swap_route(id, route)
    }
    fn is_sheltered(&self, index: i32, at: Grid) -> bool {
        self.slopes()
            .and_then(|own| own.areas.get(&index)?.sheltered.get(&at))
            .is_some_and(|&count| count > 0)
    }
    /// TriggerAvalanche 289721C
    pub(crate) fn start_avalanche(&mut self, at: Grid) {
        let Some(own) = self.avalanches() else { return };
        let (rule, index) = (own.rule.clone(), own.index(at));
        let Some(area) = own.areas.get(&index) else {
            return;
        };
        let members = |set: &Set| set.iter().map(|own| own.0).collect::<Vec<_>>();
        let (direction, enemies) = (area.direction, members(&area.enemies));
        for enemy in enemies {
            if let Some(id) = enemy.lock(self) {
                if !self.is_sheltered(index, self.grid(id)) {
                    self.hit_by_avalanche(id, direction, &rule);
                }
            }
        }
        let Some(own) = self.avalanches() else { return };
        own.moves.clear();
        let characters = own.areas.get(&index).map(|own| members(&own.characters));
        // <TriggerAvalanche>b__0 289C828: whoever is first in the direction moves first.
        let (row, col) = FOUR[usize::from(direction)];
        let mut characters: Vec<_> = characters.into_iter().flatten().collect();
        characters.sort_by_key(|who| {
            let at = who.lock(self).map(|id| self.grid(id));
            at.map(|at| -(at.row * row + at.col * col))
        });
        let mut checked = vec![];
        for who in characters {
            if let Some(id) = who.lock(self) {
                if !self.is_sheltered(index, self.grid(id)) {
                    self.sweep(id, &rule, &mut checked);
                }
            }
        }
        self.move_swept(&rule);
        let area = self.slopes().and_then(|own| own.areas.get(&index));
        for blocker in area.map(|own| members(&own.blockers)).into_iter().flatten() {
            if let Some(id) = blocker.lock(self).filter(|&id| self.alive(id)) {
                self.trigger_env(KEY, &rule.blocker_hit, Some(id));
            }
        }
    }
    /// 28962CC
    fn hit_by_avalanche(&mut self, id: Id, direction: u8, rule: &Rule) {
        if !self.alive(id) {
            return;
        }
        self.trigger_env(KEY, &rule.enemy_hit, Some(id));
        let level = rule.force - self.unit(id).mass_level();
        let force = rule.forces.at(level);
        if force > EPS {
            self.knock_back(id, DIRECTIONS[usize::from(direction)], force, true);
        }
    }
    /// 2896520
    fn sweep(&mut self, id: Id, rule: &Rule, checked: &mut Vec<Id>) {
        if self.unit(id).class.token_data().is_some() {
            if self.character(id).category != PLAIN {
                return;
            }
        } else if self.profession(id) & TRAP == 0 {
            let own = self.slopes();
            let area = own.and_then(|own| own.area_at(self.grid(id)));
            let Some(direction) = area.map(|own| own.direction) else {
                return;
            };
            if checked.contains(&id) {
                return;
            }
            checked.push(id);
            if self.finds_room(id, direction, true, rule) {
                return;
            }
        }
        self.trigger_env(KEY, &rule.character_fails, Some(id));
    }
    /// _CheckBuildable 2896844: whether they can move on, with those before them if `along`. It notes who moves.
    fn finds_room(&mut self, id: Id, direction: u8, along: bool, rule: &Rule) -> bool {
        let to = step(self.grid(id), direction);
        if self.profession(id) & (TOKEN | TRAP) != 0 || !self.on_map(to) {
            return false;
        }
        if let Some(other) = self.bottom(to) {
            let key = self.character_data(other).member.character.clone();
            if rule.grounds.contains(&key) {
                let mode = self.unit(other).mode as i32;
                let folded = |own: &(String, Vec<i32>)| own.0 == key && own.1.contains(&mode);
                if rule.folded.iter().any(folded) {
                    return false;
                }
            } else {
                let [here, there] = [id, other].map(|id| self.avalanche_index(self.grid(id)));
                if !along || here != there || !self.finds_room(other, direction, true, rule) {
                    return false;
                }
            }
        } else if self.tile(to).buildable == 0 {
            return false;
        }
        let (hp, sp) = (sort::hp_ratio(self, id), self.sp_ratio(id));
        let who = ObjectPtr::new(self, id);
        if let Some(own) = self.avalanches() {
            if own.moves.get(&who).is_none() {
                own.moves.set(who, Move { to, hp, sp });
            }
        }
        true
    }
    /// _DealRebuildList 2897A50
    fn move_swept(&mut self, rule: &Rule) {
        let Some(own) = self.avalanches() else { return };
        let mut next = own.moves.enumerator();
        while let Some(found) = self.avalanches().and_then(|own| next(&own.moves)) {
            let Ok((who, own)) = found else {
                let site = "Act46SideBattleManager._DealRebuildList";
                return self.refuse_enumeration(site, 0);
            };
            if let Some(id) = who.lock(self) {
                self.move_one(id, own, rule);
            }
        }
        if let Some(own) = self.avalanches() {
            own.moves.clear();
        }
    }
    fn move_one(&mut self, id: Id, own: Move, rule: &Rule) {
        let direction = self.unit(id).direction;
        let Some(c) = self.card_of(id) else { return };
        self.character_mut(id).allow_refund = false;
        let member = &self.card_data(c).member;
        let (key, uid) = (member.character.clone(), member.card);
        let board = self.board(self.env_board(KEY)).clone();
        self.add_card_buff(
            c,
            CardBuff {
                checker: None,
                stack_key: key.clone(),
                key,
                life: Lifetime::Next,
                board,
                owner: ObjectPtr::NULL,
                uid: Some(uid),
                advance: 0,
                source: None,
                ratio: true,
            },
        );
        let SpawnResult::Succeeded(Some(new)) =
            self.move_like_respawn(id, own.to, direction, true, true)
        else {
            return;
        };
        let ptr = ObjectPtr::new(self, new);
        let hp = (own.hp - sort::hp_ratio(self, new)) * self.unit(new).max_hp();
        self.mend(new, Modifier::hp(hp, ptr));
        let sp = (own.sp - self.sp_ratio(new)) * Fp::from(self.unit(new).sp.max);
        self.mend(new, Modifier::sp(sp, Some(ptr), ptr));
        // 2897FD8 tells the object that has left its tile. The pool gives the new one the same slot.
        self.trigger_env(KEY, &rule.character_moves, Some(id));
    }
    fn mend(&mut self, id: Id, mut change: Modifier) {
        change.flags |= Modifier::SKIP_MODIFIER_EVENT;
        self.apply_modifier(id, &mut change, false);
    }
    /// AvalancheForCharacterFromOutside 289A140
    pub(crate) fn sweep_alone(&mut self, id: Id, direction: u8) -> bool {
        let Some(own) = self.avalanches() else {
            return false;
        };
        let rule = own.rule.clone();
        if !self.alive(id) {
            return false;
        }
        if self.unit(id).class.token_data().is_some() {
            if self.character(id).category != PLAIN {
                return false;
            }
            self.trigger_env(KEY, &rule.character_fails, Some(id));
            return true;
        }
        if !self.is_operator(id) {
            return false;
        }
        if let Some(own) = self.avalanches() {
            own.moves.clear();
        }
        let moves = self.finds_room(id, direction, false, &rule);
        if moves {
            self.move_swept(&rule);
        } else {
            self.trigger_env(KEY, &rule.character_fails, Some(id));
        }
        moves
    }
}
#[cfg(test)]
mod tests;
