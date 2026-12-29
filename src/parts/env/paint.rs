//! Act27SideBattleManager (cs 65307): tiles belong to a side for a while, whose buffs those who stand on one have.
use super::*;
use crate::engine::{Arg, BuffId, CardRef, PeriodicTicker, PlayerSide};
use crate::entity::States;
use crate::entity::card::{CardBuff, CardState, Lifetime};
use crate::parts::ability::read::Row;
use crate::parts::checker::Checker;
use crate::stage::map::MotionMode;
use std::collections::BTreeMap;

pub(crate) const PAINT: &str = "env_007_act27side";
/// STMBOT_KEY 282877C.
const BOT: &str = "trap_123_stmbot";
/// EntityCategory.TRAP_OR_ITEM.
const ITEM: i32 = 2;
const START_KEYS: [&str; 2] = ["init_ally_tiles", "init_enemy_tiles"];
/// 2823518 reads them only in the game mode 16.
const GAME_CITY: [&str; 6] = [
    "retain_tile_side_under_char",
    "paint_reset_retain_char_ids",
    "paint_cross_on_unit_born",
    "paint_cross_exclude_char_ids",
    "exclude_highland_paint_tiles",
    "paint_profession_mask",
];

/// MechanismSideType, whose third value is none.
pub(crate) type Color = Option<BattleSide>;

/// What a tile gives to the units of one side.
struct Gifts {
    /// Only to those who stand on it as it changes.
    once: Vec<Arc<BuffData>>,
    /// As long as they stand on such a tile.
    keep: Vec<Arc<BuffData>>,
}
struct Rule {
    /// Of an ally tile and an enemy tile, each to allies and to enemies.
    gifts: Vec<[Gifts; 2]>,
    barred: Vec<String>,
    lasts: i32,
    period: i32,
    start: Vec<Vec<Grid>>,
}
#[derive(Clone)]
struct Tile {
    color: Color,
    /// What it becomes the next time that it looks.
    next: Color,
    lasts: PeriodicTicker,
    looks: PeriodicTicker,
}
#[derive(Clone)]
struct Guest {
    color: Color,
    buffs: Vec<BuffId>,
    /// It stays in the table until the next tick (2823F8C).
    gone: bool,
}
#[derive(Clone)]
struct Paint {
    rule: Arc<Rule>,
    tiles: Vec<(Grid, Tile)>,
    /// By the uid of the unit.
    guests: BTreeMap<u32, Guest>,
    barred: Vec<Grid>,
    bot: Option<CardRef>,
}
impl Paint {
    fn tile(&mut self, at: Grid) -> Option<&mut Tile> {
        let own = self.tiles.iter_mut().find(|own| own.0 == at)?;
        Some(&mut own.1)
    }
    /// _IsEntityValid 2823CA4
    fn guest(&mut self, uid: u32) -> Option<&mut Guest> {
        self.guests.get_mut(&uid).filter(|own| !own.gone)
    }
    /// 2823F8C
    fn sweep(&mut self) {
        self.guests.retain(|_, own| !own.gone);
    }
}

/// `(row,col)|(row,col)`
fn places(text: &str) -> Option<Vec<Grid>> {
    let each = text.split('|').filter(|own| !own.is_empty());
    let each = each.map(|own| {
        let (row, col) = own.strip_prefix('(')?.strip_suffix(')')?.split_once(',')?;
        Some(Grid {
            row: row.parse().ok()?,
            col: col.parse().ok()?,
        })
    });
    each.collect()
}
pub(crate) fn paint(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    if let Some(key) = GAME_CITY.into_iter().find(|key| load.bb.has(key)) {
        return Err(o.reject(key, Data("belongs to the game mode 16")));
    }
    let start = START_KEYS.into_iter().map(|key| {
        let rule = Data("require (row,col) separated by |");
        places(load.bb.text(key).unwrap_or("")).ok_or_else(|| o.reject(key, rule))
    });
    let start = every(start)?;
    let configs = o.get("_configs")?;
    let gifts = every(configs.items()?.map(|f| {
        let mut row = f.object()?;
        row.serialized();
        row.ignore(Unused::Battle, &["effectOnSwitchBegin"]);
        // 282544C and 28255E8: only in the game mode 16.
        let city = ["buffsToEnemyGameCity", "buffsToAllyGameCity"];
        row.ignore(Unused::Native, &city);
        let ally = Gifts {
            once: load.buffs(&mut row, "buffToAllyOnToggle")?,
            keep: load.buffs(&mut row, "buffsToAlly")?,
        };
        let enemy = Gifts {
            once: load.buffs(&mut row, "buffToEnemyOnToggle")?,
            keep: load.buffs(&mut row, "buffsToEnemy")?,
        };
        row.close();
        Ok([ally, enemy])
    }))?;
    configs.require(gifts.len() == 2, Data("require one for each side"))?;
    o.ignore(Unused::Battle, &["_tileEffectKey", "_tileEffectNightKey"]);
    let city = ["_paintProfessionMask", "_paintCrossExcludeCharIds"];
    o.ignore(Unused::Native, &city);
    let rule = Rule {
        gifts,
        barred: o.words("_tileBlackList")?,
        lasts: load.bb.int("duration").unwrap_or(60).wrapping_mul(30),
        period: o.int("tickPeriodic")?,
        start,
    };
    Ok(Arc::new(Painter(Arc::new(rule))))
}
struct Painter(Arc<Rule>);
impl Manager for Painter {
    /// 28249B0
    fn trigger(
        &self,
        b: &mut B,
        _: Part,
        name: Option<&str>,
        target: Option<Id>,
        _: Option<&BoardRef>,
    ) {
        if let Some(id) = target.filter(|_| name.is_none()) {
            b.take_color(id);
        }
    }
}
impl Component for Painter {
    /// 2823408 and 2823900
    fn init(&self, b: &mut B, me: Part) {
        let rule = &self.0;
        let mut own = Paint {
            rule: rule.clone(),
            tiles: Vec::new(),
            guests: BTreeMap::new(),
            barred: Vec::new(),
            bot: None,
        };
        own.tiles = b
            .all_tiles()
            .filter(|&at| !own.bars(b, at))
            .map(|at| {
                let tile = Tile {
                    color: None,
                    next: None,
                    lasts: PeriodicTicker::waiting(rule.lasts),
                    looks: PeriodicTicker::waiting(rule.period),
                };
                (at, tile)
            })
            .collect();
        b.env_state(me).add(own);
        // 28256E4
        let start = |b: &mut B, _: (Option<Id>, Arg)| {
            let is_bot = |&c: &CardRef| b.card_data(c).member.character == BOT;
            let bot = b.hand(PlayerSide::Default).filter(is_bot).last();
            let own = b.paint_mut().expect("its own event");
            own.bot = bot;
            for (at, color) in own.rule.clone().start() {
                b.paint_tile(at, color);
            }
        };
        b.env_listen(me.uid, BattleEvent::GameStart, Arc::new(start));
        // 2825B78
        let born = Arc::new(|b: &mut B, (id, _): (Option<Id>, Arg)| {
            let item = |id| b.is_rally(id) && b.character(id).category == ITEM;
            let Some(id) = id.filter(|&id| !item(id)) else {
                return;
            };
            let uid = b.instance_uid(id);
            let guests = &mut b.paint_mut().expect("its own event").guests;
            match guests.get(&uid) {
                None => {}
                Some(own) if own.gone => {
                    let site = "Act27SideBattleManager.OnUnitBorn";
                    return b.refuse_enumeration(site, uid);
                }
                Some(_) => return,
            }
            let new = Guest {
                color: None,
                buffs: Vec::new(),
                gone: false,
            };
            guests.insert(uid, new);
            if b.tops_tile(id) {
                b.take_color(id);
            }
        });
        b.env_listen(me.uid, BattleEvent::UnitBorn, born.clone());
        b.env_listen(me.uid, BattleEvent::RallypointReborn, born);
        // 282662C
        let gone = Arc::new(|b: &mut B, (id, _): (Option<Id>, Arg)| {
            let uid = id.map(|id| b.instance_uid(id));
            let own = b.paint_mut().expect("its own event");
            if let Some(own) = uid.and_then(|uid| own.guest(uid)) {
                own.gone = true;
                for buff in std::mem::take(&mut own.buffs) {
                    b.mark_finish(buff, true);
                }
            }
        });
        b.env_listen(me.uid, BattleEvent::UnitFinish, gone.clone());
        b.env_listen(me.uid, BattleEvent::RallypointDead, gone);
        // 282685C
        let switch = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let Some(id) = id.filter(|&id| b.tops_tile(id)) else {
                return;
            };
            if b.root_color(id).is_some() {
                let uid = b.instance_uid(id);
                let own = b.paint_mut().expect("its own event");
                if let Some(own) = own.guest(uid) {
                    own.color = None;
                }
                b.take_color(id);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitSwitchSide, Arc::new(switch));
    }
    /// 2824088
    fn tick(&self, b: &mut B, _: Part, _: Fp) {
        fn own(b: &mut B) -> &mut Paint {
            b.paint_mut().expect("its own tick")
        }
        own(b).sweep();
        for i in 0..own(b).tiles.len() {
            // 2829964
            let (at, tile) = &mut own(b).tiles[i];
            if tile.color.is_none() {
                continue;
            }
            if tile.lasts.due() {
                tile.next = None;
            }
            if tile.looks.due() && tile.next != tile.color {
                let (at, next) = (*at, tile.next);
                b.change_color(at, next);
                own(b).tiles[i].1.lasts.restart();
            }
        }
        own(b).sweep();
    }
}
impl Rule {
    fn start(&self) -> impl Iterator<Item = (Grid, Color)> {
        let colors = [Some(BattleSide::Ally), Some(BattleSide::Enemy)];
        let each = self.start.iter().zip(colors);
        each.flat_map(|(places, color)| places.iter().map(move |&at| (at, color)))
    }
}
impl Paint {
    /// _CheckTileInBlackList 2823BA8
    fn bars(&self, b: &B, at: Grid) -> bool {
        let tile = b.tile(at);
        self.rule.barred.iter().any(|key| **key == *tile.key)
            || self.barred.contains(&at)
            || tile.highland && tile.buildable == 0
    }
}
impl B {
    fn paint_mut(&mut self) -> Option<&mut Paint> {
        self.manager_state(PAINT)
    }
    /// Whether `id` is what Tile.GetCharacter gives, unless it is no character at all.
    fn tops_tile(&self, id: Id) -> bool {
        !self.is_character(id) || self.root_tile(id).and_then(|at| self.bottom(at)) == Some(id)
    }
    /// TryGetTileSideType 28273CC of the root tile.
    fn root_color(&self, id: Id) -> Option<Color> {
        let at = self.root_tile(id)?;
        self.tile_color(at)
    }
    pub(crate) fn tile_color(&self, at: Grid) -> Option<Color> {
        let own = self.env(PAINT)?.find::<Paint>()?;
        let tile = own.tiles.iter().find(|own| own.0 == at)?;
        Some(tile.1.color)
    }
    /// CheckEntityRootTileSideType 28272BC
    fn stands_on(&self, id: Id, color: Color) -> bool {
        let Some(own) = self.env(PAINT).and_then(|env| env.find::<Paint>()) else {
            return false;
        };
        let uid = self.instance_uid(id);
        own.guests.get(&uid).is_some_and(|own| !own.gone)
            && self.root_tile(id).is_some_and(|at| !own.bars(self, at))
            && self.root_color(id) == Some(color)
    }
    /// _IsSwitchable 2823D98
    fn paintable(&self, at: Grid) -> bool {
        let own = self.env(PAINT).and_then(|env| env.find::<Paint>());
        self.tile_color(at).is_some() && own.is_some_and(|own| !own.bars(self, at))
    }
    /// AddTileBlackList 2827480
    pub(crate) fn bar_paint(&mut self, at: Grid) {
        if let Some(own) = self.paint_mut().filter(|own| !own.barred.contains(&at)) {
            own.barred.push(at);
        }
    }
    /// ToggleTileSideType 2825A30: a tile without a color takes it at once.
    pub(crate) fn paint_tile(&mut self, at: Grid, color: Color) {
        if !self.on_map(at) || !self.paintable(at) {
            return;
        }
        if self.tile_color(at) == Some(None) {
            self.change_color(at, color);
        }
        if let Some(tile) = self.paint_mut().and_then(|own| own.tile(at)) {
            tile.next = color;
            tile.lasts.restart();
        }
    }
    /// DoToggleTileSideType 282419C
    fn change_color(&mut self, at: Grid, color: Color) {
        if !self.paintable(at) {
            return;
        }
        let enemies = self.enemies_on(at).iter();
        let enemies: Vec<_> = enemies.map(|&id| ObjectPtr::new(self, id)).collect();
        for enemy in enemies {
            if let Some(id) = enemy.lock(self) {
                self.refresh_guest(id, color, true);
            }
        }
        if let Some(id) = self.bottom(at) {
            self.refresh_guest(id, color, true);
        }
        let Some(own) = self.paint_mut() else { return };
        let bot = own.bot.filter(|_| color == Some(BattleSide::Ally));
        if let Some(tile) = own.tile(at) {
            (tile.color, tile.next) = (color, color);
        }
        let Some(bot) = bot.filter(|&bot| self.card(bot).state == CardState::Respawning) else {
            return;
        };
        let buff = CardBuff {
            checker: None,
            key: String::new(),
            board: self.board(self.env_board(PAINT)).clone(),
            ratio: false,
            owner: ObjectPtr::NULL,
            stack_key: String::new(),
            advance: 0,
            uid: None,
            source: None,
            life: Lifetime::Immediate,
        };
        self.add_card_buff(bot, buff);
    }
    fn take_color(&mut self, id: Id) {
        if let Some(color) = self.root_color(id) {
            self.refresh_guest(id, color, false);
        }
    }
    /// RefreshEntityBuffs 2824FD4: `turns` is whether the tile changes under it.
    fn refresh_guest(&mut self, id: Id, color: Color, turns: bool) {
        let flies = self.is_enemy(id) && self.enemy(id).motion == MotionMode::Fly;
        let color = color.filter(|_| !flies);
        let uid = self.instance_uid(id);
        let Some(own) = self.paint_mut() else { return };
        let rule = own.rule.clone();
        let Some(guest) = own.guest(uid).filter(|own| own.color != color) else {
            return;
        };
        for buff in std::mem::take(&mut guest.buffs) {
            self.mark_finish(buff, true);
        }
        let side = self.unit(id).side as usize;
        let gifts = color.and_then(|color| rule.gifts[color as usize].get(side));
        if let Some(gifts) = gifts {
            let give = |b: &mut Self, data: &Arc<BuffData>| {
                let board = data.join(b.board(b.env_board(PAINT)));
                b.create_buff((id, None), data, board, None, None)
            };
            for data in gifts.once.iter().filter(|_| turns) {
                give(self, data);
            }
            let stays = self.paint_mut().is_some_and(|own| own.guest(uid).is_some());
            for data in gifts.keep.iter().filter(|_| stays) {
                let new = give(self, data);
                let guest = self.paint_mut().and_then(|own| own.guest(uid));
                if let Some((guest, new)) = guest.zip(new) {
                    guest.buffs.push(new);
                }
            }
        }
        if let Some(guest) = self.paint_mut().and_then(|own| own.guest(uid)) {
            guest.color = color;
        }
    }
}

/// Act27SideChecker 309833C: whether its owner stands on a tile of this side.
#[derive(Debug)]
struct OnColor(Color);
pub(crate) fn on_color(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let name = "_targetSideType";
    Ok(Arc::new(OnColor(match r.whole(name)? {
        0 => Some(BattleSide::Ally),
        1 => Some(BattleSide::Enemy),
        2 => None,
        _ => return Err(r.reject(name, Data("require ALLY, ENEMY or NONE"))),
    })))
}
impl Checker for OnColor {
    fn init(&self, _: &mut States) {}
    fn load(&self, _: &mut B, _: &AbilityRef) {}
    fn attached(&self, _: &mut B, _: &AbilityRef) {}
    fn detached(&self, _: &mut B, _: &AbilityRef) {}
    fn initial(&self, b: &B, a: &AbilityRef) -> bool {
        let owner = b.ability(a).owner.lock(b);
        owner.is_some_and(|id| b.stands_on(id, self.0))
    }
    fn tick(&self, b: &mut B, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
}
#[cfg(test)]
mod tests;
