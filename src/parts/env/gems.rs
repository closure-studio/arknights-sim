//! Act35SideBattleManager (cs 68616): gems are enemies on tiles. Those that touch are an area, and it goes as a whole
//! as soon as they are all clear and touch by clear ones alone.
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::scheduler::summon::{RouteSpawn, RuntimeSpawn};
use crate::engine::{Arg, PlayerSide};
use crate::entity::{DamageType, Dictionary};
use crate::parts::tile::{Handler, TileHandler};
use crate::stage::map::{FOUR, MotionMode};

pub(crate) const GEMS: &str = "env_017_act35side";
/// GEMS_ENEMY_ID and LINK_TRAP_ID (cs 68735).
const GEM: &str = "enemy_10009_sggem";
const LINK: &str = "trap_182_sglink";
/// ExcludedTileKey 2839620
const BARRED: [&str; 5] = [
    "tile_telin",
    "tile_telout",
    "tile_hole",
    "tile_start",
    "tile_end",
];
/// The neighbours of a tile, by row and column, in the order in which native asks for them.
const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
/// AREA_ID_PARAM: an area has the number of its first tile, and each patch in it one more than the last.
const PATCHES: i32 = 1000;
/// INIT_AREA_FLAG: a gem that has no area yet.
const NEW: i32 = -1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Clear,
    Polluted,
}
/// What the gems give to others and to each other.
struct Rule {
    /// To a character who was there before the polluted gem, and to one who comes after it.
    before: Vec<Arc<BuffData>>,
    after: Vec<Arc<BuffData>>,
    enemies: Vec<Arc<BuffData>>,
    link: Vec<Arc<BuffData>>,
    /// They show a side where another gem is, or from which damage comes. One for each of `SIDES`.
    links: Vec<Arc<BuffData>>,
    hits: Vec<Arc<BuffData>>,
}
#[derive(Clone, Copy, Default)]
struct Cell {
    kind: Option<Kind>,
    /// 0 is none.
    /// shortcut: the area of (0, 0) has this number too, which native takes for none; no level has a gem there.
    area: i32,
}
#[derive(Clone)]
struct Gem {
    enemy: ObjectPtr,
    link: bool,
}
#[derive(Clone, Default)]
struct Area {
    tiles: Vec<Grid>,
    patches: Vec<Patch>,
}
/// SubClearArea: clear gems that touch, and the polluted ones that they touch.
#[derive(Clone, Default)]
struct Patch {
    clear: Vec<Grid>,
    near: Vec<Grid>,
}
#[derive(Clone)]
struct Gems {
    rule: Arc<Rule>,
    started: bool,
    cells: Dictionary<Grid, Cell>,
    areas: Dictionary<i32, Area>,
    /// An enemy that has gone by itself still has its tile.
    gems: Dictionary<Grid, Gem>,
}

fn step(at: Grid, (row, col): (i32, i32)) -> Grid {
    Grid {
        row: at.row + row,
        col: at.col + col,
    }
}
/// HashSet.Add
fn add(list: &mut Vec<Grid>, at: Grid) {
    if !list.contains(&at) {
        list.push(at);
    }
}
impl Gems {
    /// _GetAreaId 2836CE4: the area of `at`, whatever its patch.
    fn area(&self, at: Grid) -> i32 {
        let area = self.cells.get(&at).map_or(0, |cell| cell.area);
        area / PATCHES * PATCHES
    }
    /// _ResetAreaIdMap 2835344
    fn reset(&mut self) {
        for cell in self.cells.values_mut() {
            cell.area = if cell.kind.is_some() { NEW } else { 0 };
        }
        self.areas.clear();
    }
    /// _ResetAreaIdMapByPos 2838698: the areas that a gem at `at` can join. `near` is whether it is the new one.
    fn reset_at(&mut self, at: Grid, near: bool) {
        let id = self.area(at);
        let Some(cell) = self.cells.get_mut(&at).filter(|own| own.kind.is_some()) else {
            return;
        };
        if id == 0 {
            cell.area = NEW;
            if !near {
                return;
            }
        } else if let Some(area) = self.areas.remove(&id) {
            for at in area.tiles {
                self.cells.get_mut(&at).expect("a tile").area = NEW;
            }
        }
        for side in SIDES {
            self.reset_at(step(at, side), false);
        }
    }
    /// _UpdateAreaMap 28362B8 and _UpdateAllSubArea 28363E8
    fn gather(&mut self) {
        let new = self.cells.iter().filter(|(_, cell)| cell.area == NEW);
        for at in new.map(|own| own.0).collect::<Vec<_>>() {
            self.join(at, (at.row * PATCHES + at.col) * PATCHES);
        }
        for id in self.areas.iter().map(|own| own.0).collect::<Vec<_>>() {
            self.split(id);
        }
    }
    /// _AssignAreaIdsInPrimaryMap 2838928
    fn join(&mut self, at: Grid, id: i32) {
        let new = self.cells.get_mut(&at).filter(|own| own.area == NEW);
        let Some(cell) = new else { return };
        cell.area = id;
        self.areas.ensure(id);
        let area = self.areas.get_mut(&id).expect("it was added");
        add(&mut area.tiles, at);
        for side in SIDES {
            self.join(step(at, side), id);
        }
    }
    /// _UpdateSubArea 2837018: a patch for each clear gem without one.
    fn split(&mut self, id: i32) {
        let tiles = self.areas.get(&id).map(|own| own.tiles.clone());
        for at in tiles.into_iter().flatten() {
            let cell = self.cells.get(&at).expect("a tile");
            if cell.kind == Some(Kind::Clear) && cell.area % PATCHES == 0 {
                let area = self.areas.get_mut(&id).expect("its own");
                area.patches.push(Patch::default());
                let count = area.patches.len();
                self.fill(at, id, count);
            }
        }
    }
    /// _AssignSubAreaIdsWithinArea 2838FE0, for the patch that is the last one of `count`.
    fn fill(&mut self, at: Grid, id: i32, count: usize) {
        let area = self.areas.get_mut(&id).expect("its own");
        let cell = self.cells.get_mut(&at);
        let number = id + count as i32;
        let Some(cell) = cell.filter(|own| area.tiles.contains(&at) && own.area != number) else {
            return;
        };
        let patch = &mut area.patches[count - 1];
        if cell.kind != Some(Kind::Clear) {
            return add(&mut patch.near, at);
        }
        cell.area = number;
        add(&mut patch.clear, at);
        for side in SIDES {
            self.fill(step(at, side), id, count);
        }
    }
}

// The registry gets it together with the check of the level's enemies for GEM.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Manager::fixed_enemy comes with engine package 2 of P6"
    )
)]
pub(crate) fn gems(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let audio = [
        "_gemsBornAudioKey",
        "_gemsEliminatedAudioLimit",
        "_gemsBigEliminatedAudioKey",
        "_gemsEliminatedAudioKey",
    ];
    o.ignore(Unused::Battle, &audio);
    let links = [
        "_linkEffectKeyDown",
        "_linkEffectKeyUp",
        "_linkEffectKeyLeft",
        "_linkEffectKeyRight",
    ];
    let hits = [
        "_transEffectKeyDown",
        "_transEffectKeyUp",
        "_transEffectKeyLeft",
        "_transEffectKeyRight",
    ];
    let rule = Rule {
        before: load.buffs(o, "_charLocatedBuffs")?,
        after: load.buffs(o, "_charNotLocatedBuffs")?,
        enemies: load.buffs(o, "_enemyBuffs")?,
        link: load.buffs(o, "_linkBuffs")?,
        links: every(links.into_iter().map(|name| load.buff(o, name)))?,
        hits: every(hits.into_iter().map(|name| load.buff(o, name)))?,
    };
    Ok(Arc::new(Keeper(Arc::new(rule))))
}
struct Keeper(Arc<Rule>);
impl Manager for Keeper {
    /// 28338B0
    fn trigger(
        &self,
        b: &mut B,
        _: Part,
        name: Option<&str>,
        target: Option<Id>,
        _: Option<&BoardRef>,
    ) {
        match (name, target) {
            (Some("event_switch_to_clear"), Some(id)) if b.is_enemy(id) => b.gem_clears(id),
            (Some("event_take_damage_clear"), Some(id)) => b.conduct(id),
            _ => {}
        }
    }
}
impl Component for Keeper {
    /// 28334F8
    fn init(&self, b: &mut B, me: Part) {
        let mut own = Gems {
            rule: self.0.clone(),
            started: false,
            cells: Dictionary::default(),
            areas: Dictionary::default(),
            gems: Dictionary::default(),
        };
        let check: Handler = Arc::new(LinkTiles);
        for at in b.all_tiles().collect::<Vec<_>>() {
            own.cells.set(at, Cell::default());
            b.build_checker(at, &check, true);
        }
        b.env_state(me).add(own);
        // 2836DD4
        let start = |b: &mut B, _: (Option<Id>, Arg)| {
            for at in b.all_tiles().collect::<Vec<_>>() {
                let kind = match b.tile(at).board.int("gems_type").unwrap_or(0) {
                    0 => None,
                    1 => Some(Kind::Clear),
                    2 => Some(Kind::Polluted),
                    _ => continue,
                };
                // It stays where no gem can be.
                b.mark_gem(at, kind);
                if let Some(kind) = kind {
                    b.plant_gem(at, kind);
                }
            }
            if let Some(own) = b.gems() {
                own.reset();
                own.gather();
                own.started = true;
            }
        };
        b.env_listen(me.uid, BattleEvent::GameStart, Arc::new(start));
        // 2837718
        let born = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let own = b.gems().filter(|own| own.started);
            let Some((rule, id)) = own.map(|own| own.rule.clone()).zip(id) else {
                return;
            };
            if b.is_enemy(id) {
                if &*b.enemy(id).level_key != GEM {
                    b.give(id, &rule.enemies);
                }
            } else if let Some(at) = b.root_tile(id).filter(|_| b.is_character(id)) {
                let cell = b.gems().and_then(|own| own.cells.get(&at));
                if cell.is_some_and(|own| own.kind == Some(Kind::Polluted)) {
                    b.give(id, &rule.after);
                }
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
    }
}

/// Act35SideGemsTileBuildableChecker 28399BC
struct LinkTiles;
impl TileHandler for LinkTiles {
    fn allows(&self, b: &B, at: Grid, card: Option<(PlayerSide, usize)>) -> bool {
        let squad = &b.game().expect("it asks in a battle").run.squad;
        card.is_none_or(|(_, index)| squad[index].member.character != LINK)
            || !b.bars_gems(at) && b.has_gem(at, true) != Some(true)
    }
}

impl B {
    fn gems(&mut self) -> Option<&mut Gems> {
        self.manager_state(GEMS)
    }
    fn mark_gem(&mut self, at: Grid, kind: Option<Kind>) {
        if let Some(cell) = self.gems().and_then(|own| own.cells.get_mut(&at)) {
            cell.kind = kind;
        }
    }
    /// What an environment gives has its board and no source.
    fn give(&mut self, id: Id, buffs: &[Arc<BuffData>]) {
        for data in buffs {
            let board = data.join(self.board(self.env_board(GEMS)));
            self.create_buff((id, None), data, board, None, None);
        }
    }
    /// GetGemsCount 283457C, with or without those that came after the start as clear ones.
    pub(crate) fn gem_count(&self, links: bool) -> Option<usize> {
        let own = self.env(GEMS)?.find::<Gems>()?;
        let counts = |own: &&(Grid, Gem)| links || !own.1.link;
        Some(own.gems.iter().filter(counts).count())
    }
    /// CheckIfOnGemsTile 2834760
    pub(crate) fn has_gem(&self, at: Grid, links: bool) -> Option<bool> {
        let own = self.env(GEMS)?.find::<Gems>()?;
        Some(own.gems.get(&at).is_some_and(|own| links || !own.link))
    }
    /// CheckIfOnExcludedTile 2834870
    pub(crate) fn bars_gems(&self, at: Grid) -> bool {
        self.on_map(at) && BARRED.contains(&&*self.tile(at).key)
    }
    /// Tile.isStartPosTile 2993C64 or isEndPosTile 2993BD4
    pub(crate) fn is_end_tile(&self, at: Grid) -> bool {
        let key = &self.tile(at).key;
        key.contains("tile_start") || key.contains("tile_end")
    }
    /// SummonGemsEnemyOnTileWithoutRefresh 2835588
    pub(crate) fn plant_gem(&mut self, at: Grid, kind: Kind) -> bool {
        if self.has_gem(at, true) != Some(false)
            || !self.on_map(at)
            || self.is_end_tile(at)
            || self.bars_gems(at)
            || self.tile(at).highland
        {
            return false;
        }
        let clear = kind == Kind::Clear;
        let request = RuntimeSpawn {
            host: None,
            start: at,
            end: at,
            mode: MotionMode::Walk,
            // WAIT_TIME (cs 68733)
            wait: 9_999_999.,
            offset: 0.,
            avoid_highland: false,
            custom: None,
            grant: None,
            spawn: RouteSpawn {
                harmless: clear,
                summon: true,
                ..RouteSpawn::default()
            },
        };
        let Some(id) = self.spawn_runtime(MAIN, GEM, request) else {
            return false;
        };
        let enemy = ObjectPtr::new(self, id);
        let Some(own) = self.gems() else { return false };
        let (rule, link) = (own.rule.clone(), clear && own.started);
        own.gems.set(at, Gem { enemy, link });
        if clear {
            self.switch_ability_mode(id, 1, false, false, false);
            if link && !rule.link.is_empty() {
                self.give(id, &rule.link);
                self.show_sides(id, at, &rule.links, |own, at| own.gems.get(&at).is_some());
            }
        }
        self.mark_gem(at, Some(kind));
        if let Some(id) = self.bottom(at).filter(|_| !clear) {
            self.give(id, &rule.before);
        }
        true
    }
    /// _AddLinkEffectBuff 2835CE0 and _AddTransEffectBuff 28373F4
    fn show_sides(
        &mut self,
        id: Id,
        at: Grid,
        buffs: &[Arc<BuffData>],
        shows: impl Fn(&Gems, Grid) -> bool,
    ) {
        for (side, data) in SIDES.into_iter().zip(buffs) {
            if self.gems().is_some_and(|own| shows(own, step(at, side))) {
                let board = data.join(&Blackboard::default());
                self.create_buff((id, None), data, board, None, None);
            }
        }
    }
    /// SummonGemsEnemyOnLine 283610C: on both sides of `at`.
    pub(crate) fn plant_line(&mut self, at: Grid, kind: Kind, direction: u8) {
        let (row, col) = FOUR[usize::from(direction)];
        let back = (-row, -col);
        let line = self.ray(at, (row, col)).into_iter();
        for at in line.chain(self.ray(step(at, back), back)) {
            self.plant_gem(at, kind);
        }
        self.settle_gems();
    }
    fn ray(&self, at: Grid, side: (i32, i32)) -> Vec<Grid> {
        let tiles = std::iter::successors(Some(at), |&at| Some(step(at, side)));
        tiles.take_while(|&at| self.on_map(at)).collect()
    }
    /// EliminateGemsByPositionAndDirection 2834970
    pub(crate) fn raze_gems(&mut self, at: Grid, direction: u8) {
        let mut gone = Vec::new();
        for at in self.ray(at, FOUR[usize::from(direction)]) {
            self.mark_gem(at, None);
            if let Some(gem) = self.gems().and_then(|own| own.gems.remove(&at)) {
                self.uncover(at);
                gone.push(gem);
            }
        }
        for gem in gone {
            self.shatter(&gem);
        }
        self.settle_gems();
    }
    /// _CountAndRemoveGems 2835290
    fn shatter(&mut self, gem: &Gem) {
        if let Some(id) = gem.enemy.lock(self) {
            self.suicide(id, true, true);
        }
    }
    /// _RemoveDeBuffsFromCharacter 2834F14
    fn uncover(&mut self, at: Grid) {
        let rule = self.gems().map(|own| own.rule.clone());
        if let Some((rule, id)) = rule.zip(self.bottom(at)) {
            for data in rule.before.iter().chain(&rule.after) {
                self.unstack_buffs(id, &data.key, None, (1, true));
            }
        }
    }
    /// RefreshAndCheckMap 28354AC
    pub(crate) fn settle_gems(&mut self) {
        let Some(own) = self.gems() else { return };
        own.reset();
        own.gather();
        // 283656C
        let mut next = own.areas.enumerator();
        let mut gone = Vec::new();
        while let Some(area) = self.gems().and_then(|own| next(&own.areas)) {
            let Ok((id, _)) = area else {
                let site = "Act35SideBattleManager._CheckAndEliminateGemsInMap";
                return self.refuse_enumeration(site, 0);
            };
            if self.burst(id) {
                gone.push(id);
            }
        }
        if let Some(own) = self.gems() {
            for id in gone {
                own.areas.remove(&id);
            }
        }
    }
    /// RefreshAndCheckMapByPos 283600C
    pub(crate) fn settle_gem(&mut self, at: Grid) {
        let Some(own) = self.gems() else { return };
        own.reset_at(at, true);
        own.gather();
        let id = own.area(at);
        self.settle_area(id);
    }
    fn settle_area(&mut self, id: i32) {
        if self.burst(id) {
            if let Some(own) = self.gems() {
                own.areas.remove(&id);
            }
        }
    }
    /// _CheckAndEliminateGemsInArea 2837258: whether the area goes.
    fn burst(&mut self, id: i32) -> bool {
        let area = self.gems().and_then(|own| own.areas.get(&id));
        let Some(Area { tiles, patches }) = area else {
            return false;
        };
        // 2837F70
        if patches.len() != 1 || patches[0].clear.len() != tiles.len() {
            return false;
        }
        for at in tiles.clone() {
            let Some(own) = self.gems() else { break };
            own.cells.set(at, Cell::default());
            if let Some(gem) = own.gems.remove(&at) {
                self.shatter(&gem);
            }
        }
        true
    }
    /// _OnGemsClear 2833AE0
    fn gem_clears(&mut self, id: Id) {
        let at = self.grid(id);
        self.mark_gem(at, Some(Kind::Clear));
        self.uncover(at);
        let Some(own) = self.gems() else { return };
        let id = own.area(at);
        let Some(area) = own.areas.get_mut(&id) else {
            return;
        };
        area.patches.clear();
        for at in &area.tiles {
            own.cells.get_mut(at).expect("a tile").area = id;
        }
        own.split(id);
        self.settle_area(id);
    }
    /// _OnClearGemsTakeDamage 2833E94: to the polluted gems that its patch touches.
    fn conduct(&mut self, id: Id) {
        let at = self.grid(id);
        let Some(own) = self.gems() else { return };
        let (rule, area) = (own.rule.clone(), own.area(at));
        let number = own.cells.get(&at).map_or(0, |own| own.area - area);
        let patch = usize::try_from(number - 1).ok().and_then(|index| {
            let area = own.areas.get(&area)?;
            area.patches.get(index).cloned()
        });
        let Some(Patch { clear, near }) = patch else {
            return;
        };
        for at in near {
            let gem = self.gems().and_then(|own| own.gems.get(&at).cloned());
            let Some((gem, target)) = gem.and_then(|own| Some((own.enemy.lock(self)?, own.enemy)))
            else {
                continue;
            };
            // CONDUCTED_DAMAGE (cs 68740)
            let one = Fp::from(1);
            let info = AttackInfo::new(one, DamageType::Physical, one);
            let mut damage = self.damage_by_atk(Some(id), gem, info, false);
            self.apply_modifier(gem, &mut damage, false);
            if let Some(gem) = target.lock(self) {
                self.show_sides(gem, at, &rule.hits, |own, at| {
                    own.gems.get(&at).is_some() && clear.contains(&at)
                });
            }
        }
    }
}
#[cfg(test)]
mod tests;
