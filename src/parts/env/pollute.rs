//! PollutedAreaManager (cs 788576): water tiles that touch are an area, whose value they follow.
use super::*;
use crate::engine::{Arg, PeriodicTimer};
use crate::entity::Dictionary;
use crate::math::EPS;
use std::collections::BTreeMap;

pub(crate) const POLLUTED: &str = "env_010_act31side_pollute";
/// EXCLUDED_TILE_KEY (2948F2C).
const DRY: [&str; 3] = ["tile_telin", "tile_telout", "tile_hole"];
const MOST: i32 = 100;

#[derive(Clone, Default)]
struct Water {
    value: i32,
    /// What it still gives to its area.
    extra: i32,
    area: Option<usize>,
}
#[derive(Clone)]
struct Pollution {
    tiles: Dictionary<Grid, Water>,
    /// What the tiles of each area go towards. An area that is built anew has a new number.
    targets: Vec<i32>,
    timer: PeriodicTimer,
    steps: i32,
}

struct Start(BTreeMap<(i32, i32), i32>);
/// 2944374
pub(crate) fn pollution(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let field = "init_pollut_value";
    let bad = |o: &Object<'_>| {
        let rule = Data("require whole numbers row, column, value for different tiles");
        o.reject(field, rule)
    };
    let mut start = BTreeMap::new();
    if let Some(text) = load.bb.text(field) {
        let numbers = text.split(['|', ':', ',']).map(|n| n.trim().parse());
        let numbers: Vec<i32> = numbers
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| bad(o))?;
        for row in numbers.chunks(3) {
            let &[row, col, value] = row else {
                return Err(bad(o));
            };
            if start.insert((row, col), value.clamp(0, MOST)).is_some() {
                return Err(bad(o));
            }
        }
    }
    Ok(Arc::new(Start(start)))
}
impl Manager for Start {}
impl Component for Start {
    fn init(&self, b: &mut B, me: Part) {
        let born = Arc::new(move |b: &mut B, (target, _): (Option<Id>, Arg)| {
            let change = Change {
                target,
                ..Default::default()
            };
            b.change_env(me.uid, change);
        });
        b.env_listen(me.uid, BattleEvent::UnitBorn, born.clone());
        b.env_listen(me.uid, BattleEvent::RallypointReborn, born);
        // 2947A14
        let gone = move |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let dam = id.filter(|&id| b.has_group_tag(id, &["trap_dhtl".into()]));
            if let Some(at) = dam.and_then(|id| b.root_tile(id)) {
                b.restore_tile(at);
                b.rebuild_pollution(at);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitFinish, Arc::new(gone));
    }
    /// 2944280
    fn post_init(&self, b: &mut B, me: Part) {
        let mut own = Pollution {
            tiles: Dictionary::default(),
            targets: Vec::new(),
            timer: PeriodicTimer::new(Fp::from_float(0.2)),
            steps: 0,
        };
        for at in b.all_tiles() {
            let tile = b.tile(at);
            if !tile.highland && !DRY.contains(&&*tile.key) {
                let value = self.0.get(&(at.row, at.col)).copied().unwrap_or(0);
                own.tiles.set(
                    at,
                    Water {
                        value,
                        ..Default::default()
                    },
                );
            }
        }
        let all = own.tiles.iter().map(|(at, _)| *at).collect();
        own.gather(b, all);
        let mut lit = Vec::new();
        for at in b.all_tiles() {
            let Some(tile) = own.tiles.get_mut(&at) else {
                continue;
            };
            let target = tile.area.map_or(0, |area| own.targets[area]);
            // An area without any keeps its tiles as they are.
            if target > 0 {
                tile.value = target;
                lit.push((at, target));
            }
        }
        b.env_state(me).add(own);
        notify(b, me, lit);
    }
    /// 29454A4
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let own = b.env_state(me).get_mut::<Pollution>();
        if !own.timer.update(dt) {
            return;
        }
        own.timer.restart();
        // 29455FC
        for tile in own.tiles.values_mut().filter(|tile| tile.extra > 0) {
            if let Some(area) = tile.area {
                tile.extra -= 1;
                own.targets[area] = (own.targets[area] + 1).min(MOST);
            }
        }
        let due = own.steps % 5 == 0;
        own.steps = own.steps % 5 + 1;
        if due {
            // 2945990
            for tile in own.tiles.values_mut() {
                if let Some(target) = tile.area.map(|area| own.targets[area]) {
                    if tile.value != target {
                        tile.value = next(tile.value, target);
                    }
                }
            }
            let lit = own.tiles.iter().map(|(at, tile)| (*at, tile.value));
            let lit = lit.collect();
            notify(b, me, lit);
        }
    }
}
/// 294883C with the speeds of 2948A64. One less than 10 above its target falls past it, even below 0, and any
/// other lands on it.
fn next(value: i32, target: i32) -> i32 {
    let value = value.max(0);
    let speed = match value.cmp(&target) {
        std::cmp::Ordering::Less => (target - value - 1) / 25 + 1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => -10,
    };
    (value + speed).min(target)
}
fn notify(b: &mut B, me: Part, lit: Vec<(Grid, i32)>) {
    for (at, value) in lit {
        let change = Change {
            tile: Some(at),
            value: Some(value),
            ..Default::default()
        };
        b.change_env(me.uid, change);
    }
}
fn around(at: Grid) -> impl Iterator<Item = Grid> {
    let steps = [(0, -1), (0, 1), (-1, 0), (1, 0)].into_iter();
    steps.map(move |(row, col)| Grid {
        row: at.row + row,
        col: at.col + col,
    })
}

impl Pollution {
    /// CheckTileIsWaterField 2946920.
    fn water(&self, b: &B, at: Grid) -> Option<&Water> {
        let own = self.tiles.get(&at)?;
        (b.tile(at).conditions == 1).then_some(own)
    }
    /// 2944860 and 2946350, then 2944FD8: new areas for `tiles`. Every area, also an old one, then goes at least
    /// towards its most polluted tile.
    fn gather(&mut self, b: &B, tiles: Vec<Grid>) {
        for at in &tiles {
            self.tiles.get_mut(at).expect("a water tile").area = None;
        }
        let first = self.targets.len();
        for at in tiles {
            let mut open = vec![at];
            let area = self.targets.len();
            while let Some(at) = open.pop() {
                let new = |tile: &Water| tile.area.is_none_or(|area| area < first);
                if self.water(b, at).is_some_and(new) {
                    self.tiles.get_mut(&at).expect("a water tile").area = Some(area);
                    open.extend(around(at));
                }
            }
            self.targets.push(0);
        }
        for (_, tile) in self.tiles.iter() {
            if let Some(area) = tile.area {
                self.targets[area] = self.targets[area].max(tile.value);
            }
        }
    }
}
impl B {
    fn pollution(&self) -> Option<&Pollution> {
        self.env(POLLUTED)?.find()
    }
    pub(crate) fn is_water(&self, at: Grid) -> bool {
        self.water_value(at, false).is_some()
    }
    /// What pollutes the water at `at` (2946D1C), or where its area goes (2946F50).
    pub(crate) fn water_value(&self, at: Grid, area: bool) -> Option<i32> {
        let own = self.pollution()?;
        let tile = own.water(self, at)?;
        let target = tile.area.map(|area| own.targets[area]);
        Some(target.filter(|_| area).unwrap_or(tile.value))
    }
    /// AddAreaPolluteValue 2947194: at once, and by a negative value too.
    pub(crate) fn pollute_area(&mut self, at: Grid, by: i32) {
        if self.is_water(at) {
            let own = self.manager_state::<Pollution>(POLLUTED).expect("water");
            if let Some(area) = own.tiles.get(&at).and_then(|tile| tile.area) {
                own.targets[area] = (own.targets[area] + by).clamp(0, MOST);
            }
        }
    }
    /// AddTileExtraTgtPollute 29472B4: one of it with each beat of the timer.
    pub(crate) fn pollute_slowly(&mut self, at: Grid, by: i32) {
        if self.is_water(at) {
            let own = self.manager_state::<Pollution>(POLLUTED).expect("water");
            own.tiles.get_mut(&at).expect("water").extra += by;
        }
    }
    /// 3162FD4 and 31625D4, around a unit that is not over water: what each area gets that a tile within `radius` is of.
    pub(crate) fn pollute_around(&mut self, id: Id, radius: f32, by: i32) {
        let Some(own) = self.pollution() else { return };
        let [x, y, _] = self.root_position(id);
        // LitePhysicsUtil.FindTilesInCircleByMapPos 2AAA788, in columns from the left.
        let mut tiles: Vec<_> = self.all_tiles().collect();
        tiles.retain(|at| {
            let (a, b) = at.center();
            ((a - x) * (a - x) + (b - y) * (b - y)).sqrt() - radius.max(0.) <= EPS
        });
        tiles.sort_by_key(|at| at.col);
        // 31630C8 and the like do not look at the first one.
        let mut first = true;
        tiles.retain(|&at| std::mem::take(&mut first) || own.water(self, at).is_some());
        let mut areas = Vec::new();
        let tiles: Vec<_> = tiles
            .into_iter()
            .map(|at| (at, own.tiles.get(&at).map(|tile| tile.area)))
            .collect();
        if tiles.len() > 1 && tiles[0].1.is_none() {
            // 294A1DC reads the area of nothing, and throws.
            return self.refuse_enumeration("PollutedAreaManager.RemoveTilesInSameArea", 0);
        }
        for (at, area) in tiles {
            // 2946A30 keeps the first tile of each area.
            if !areas.contains(&area) {
                areas.push(area);
                self.pollute_slowly(at, by);
            }
        }
    }
    /// RebuildCurAreaWithTile 2945BC4, after `at` has become a dam or water again: with all that it separates or joins.
    pub(crate) fn rebuild_pollution(&mut self, at: Grid) {
        let Some(mut own) = self.pollution().cloned() else {
            return;
        };
        let Some(tile) = own.tiles.get(&at) else {
            return;
        };
        // 2945CB0: RIDGE_FIELD is that of a dam.
        let mut areas = Vec::new();
        if self.tile(at).conditions == 64 {
            let Some(area) = tile.area else { return };
            areas.push(area);
        } else {
            let sides = around(at).filter_map(|at| own.water(self, at));
            areas.extend(sides.filter_map(|tile| tile.area));
        }
        let related = |&&(grid, ref tile): &&(Grid, Water)| {
            grid == at || tile.area.is_some_and(|area| areas.contains(&area))
        };
        let tiles = own.tiles.iter().filter(related).map(|(at, _)| *at);
        let tiles = tiles.collect();
        own.gather(self, tiles);
        *self.manager_state(POLLUTED).expect("water") = own;
    }
}
#[cfg(test)]
mod tests;
