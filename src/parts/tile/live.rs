use super::{Hole, Plain, TileClass};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, Fp, InstanceId, Listener, ObjectPtr, PeriodicTicker,
    PlayerSide, TargetOptions,
};
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
struct Fixed;
impl TileClass for Fixed {
    fn is_fixed_dynamic(&self) -> bool {
        true
    }
    fn accepts_switch(&self, b: &B, g: Grid, id: InstanceId) -> bool {
        let d = b.tile(g).terrain.as_ref().unwrap();
        TargetOptions::bind_from(d.options.clone(), b, d.side, ObjectPtr::NULL).verify(b, id)
    }
}
#[derive(Debug)]
struct Height(f32);
impl TileClass for Height {
    fn init(&self, b: &mut B, g: Grid) {
        b.tile_mut(g).height += self.0;
    }
}
#[derive(Debug)]
struct Toggle {
    build: i32,
    pass: u8,
    advanced: i32,
    obstacle: bool,
    high: Option<bool>,
}
#[derive(Clone, Copy)]
struct Price(i32);
impl TileClass for Toggle {
    fn init(&self, b: &mut B, g: Grid) {
        let cost = b.tile(g).board.int("cost").unwrap_or(0);
        b.cell_state(g).add(Price(cost));
    }
    fn triggerable(&self, b: &B, g: Grid, n: i32) -> bool {
        n < 1 && b.game().unwrap().cost() >= b.cell(g).get::<Price>().0
    }
    fn trigger(&self, b: &mut B, g: Grid, _: i32) {
        let mut tile = b.tile(g).clone();
        tile.buildable = self.build;
        tile.passable = self.pass;
        tile.conditions = self.advanced;
        tile.cost = tile.class.move_cost(self.obstacle);
        if let Some(high) = self.high {
            tile.highland = high;
        }
        b.try_tile(g, tile, false);
    }
}
#[derive(Debug)]
struct Refresh;
impl TileClass for Refresh {
    fn ticking(&self) -> bool {
        true
    }
    fn init(&self, b: &mut B, g: Grid) {
        b.cell_state(g).add(PeriodicTicker::waiting(10));
    }
    fn tick(&self, b: &mut B, g: Grid, _: Fp) {
        if b.cell_state(g).get_mut::<PeriodicTicker>().due() {
            let enemies = b.enemies_on(g).to_vec();
            for id in enemies {
                b.grant_tile(g, id, true, false);
            }
        }
    }
}
#[derive(Debug)]
struct Reed([String; 3]);
#[derive(Clone, Default)]
pub(crate) struct Fire([Fp; 3]);
impl TileClass for Reed {
    fn is_fixed_dynamic(&self) -> bool {
        true
    }
    fn accepts_switch(&self, b: &B, g: Grid, id: InstanceId) -> bool {
        Fixed.accepts_switch(b, g, id)
    }
    fn ticking(&self) -> bool {
        true
    }
    fn initial_mode(&self, t: &crate::stage::Tile, _: usize) -> usize {
        t.board.int("mode").unwrap_or(0) as usize
    }
    fn init(&self, b: &mut B, g: Grid) {
        b.cell_state(g).add(Fire::default());
    }
    fn switched(&self, b: &mut B, g: Grid, _: usize) {
        *b.cell_state(g).get_mut::<Fire>() = Fire::default();
    }
    fn tick(&self, b: &mut B, g: Grid, dt: Fp) {
        let k = match b.tile_mode(g) {
            Some(1) => usize::from(b.bottom(g).is_some()),
            Some(2) => 2,
            _ => return,
        };
        let limit = Fp::from_float(b.tile(g).board.number(&self.0[k]).unwrap_or_default());
        let time = &mut b.cell_state(g).get_mut::<Fire>().0[k];
        *time = *time + dt;
        if time.below(limit) {
            return;
        }
        if k != 0 {
            b.switch_tile(g, if k == 1 { 2 } else { 0 });
            return;
        }
        // 25BF054–1C8: the order also numbers grants on occupied neighbours.
        for (row, col) in [(-1, 0), (0, -1), (0, 1), (1, 0)] {
            let to = Grid {
                row: g.row + row,
                col: g.col + col,
            };
            if b.on_map(to) && b.cell(to).find::<Fire>().is_some() && b.tile_mode(to) == Some(0) {
                b.switch_tile(to, 1);
            }
        }
    }
}
#[derive(Debug)]
struct CoopStart(String);
#[derive(Clone)]
struct Direction {
    effect: Option<(String, String)>,
}
impl TileClass for CoopStart {
    fn is_fixed_dynamic(&self) -> bool {
        true
    }
    fn accepts_switch(&self, b: &B, g: Grid, id: InstanceId) -> bool {
        Fixed.accepts_switch(b, g, id)
    }
    fn init(&self, b: &mut B, g: Grid) {
        let board = &b.tile(g).board;
        let side = match board.text("side") {
            Some("Side_A") => PlayerSide::SideA,
            Some("Side_B") => PlayerSide::SideB,
            _ => PlayerSide::Default,
        };
        let direction = board.text("direction").unwrap_or("down").to_owned();
        b.cell_state(g).add(Direction { effect: None });
        for (event, dead) in [(BattleEvent::LifeZero, true), (BattleEvent::Revive, false)] {
            let effect = (self.0.clone(), direction.clone());
            let cb: Listener = Arc::new(move |b, (_, arg)| {
                let Arg::Side(who) = arg else {
                    return;
                };
                if who == side || who == PlayerSide::Default {
                    b.cell_state(g).get_mut::<Direction>().effect = dead.then(|| effect.clone());
                }
            });
            b.events.listen(event, false, &cb);
        }
    }
}
pub(crate) type New = fn(&mut dyn Fields) -> Result<Arc<dyn TileClass>>;
#[derive(Debug)]
struct Season(Vec<(Vec<i32>, crate::engine::Blackboard)>);
impl TileClass for Season {
    fn init(&self, b: &mut B, g: Grid) {
        let Some(season) = b.game().unwrap().inputs.sandbox.as_ref().map(|s| s.season) else {
            return;
        };
        let board = &mut b.tile_mut(g).board;
        for (seasons, src) in &self.0 {
            if seasons.contains(&season) {
                board.assign(src);
            }
        }
        if board.int("value").unwrap_or(0) > 0 {
            b.advanced_mask(g, 2, false, false);
            b.advanced_mask(g, 1, true, false);
            b.overwrite_buildable(g, 1);
        }
    }
}
#[derive(Debug)]
struct Pairs(crate::engine::Blackboard);
impl TileClass for Pairs {
    fn preprocess(&self, tile: &mut crate::stage::Tile) {
        tile.board.assign(&self.0);
    }
}
pub(crate) const BEHAVIOURS: &[(&str, New)] = &[
    (super::trigger::UNIFORM, |r| {
        super::trigger::uniform(r, || Ok(Arc::default()))
    }),
    ("Torappu.Battle.TileBlackboard", |r| {
        Ok(Arc::new(Pairs(crate::parts::buff::data_pairs(
            r,
            "_blackboardPairs",
        )?)))
    }),
    ("Torappu.Battle.SandboxSeasonCheckerWithBlackboard", |r| {
        let mut configs = vec![];
        r.each("_configList", &mut |c| {
            configs.push((
                c.numbers("validSeason")?,
                crate::parts::buff::data_pairs(c, "blackboard")?,
            ));
            Ok(())
        })?;
        Ok(Arc::new(Season(configs)))
    }),
    ("Torappu.Battle.Tiles.UpdateTileHeight", |r| {
        Ok(Arc::new(Height(r.real("_heightOffset")?)))
    }),
];
// Their range references are resolved by stage::prefab::tile with the full hierarchy.
fn needs_range(r: &mut dyn Fields) -> Result<Arc<dyn TileClass>> {
    Err(r.reject("range", Data("require the tile hierarchy")))
}
pub(crate) const TILES: &[(&str, New)] = &[
    (super::trigger::CAST, needs_range),
    (super::trigger::BUTTON, needs_range),
    ("Torappu.Battle.Tile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.HoleTile", |_| Ok(Arc::new(Hole))),
    ("Torappu.Battle.BuffTile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.UpdateableBuffTile", |_| {
        Ok(Arc::new(Refresh))
    }),
    ("Torappu.Battle.CooperateStartTile", |r| {
        Ok(Arc::new(CoopStart(
            r.word("_directEffectKey")?.unwrap_or_default(),
        )))
    }),
    ("Torappu.Battle.DynamicBuffTile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.DynamicBuffTileFixed", |_| {
        Ok(Arc::new(Fixed))
    }),
    ("ReedTile", |r| {
        r.ignore(crate::read::Unused::Battle, &["_igniteEffectGroup"]);
        let mut key = |s| r.word(s).map(Option::unwrap_or_default);
        Ok(Arc::new(Reed([
            key("_igniteDurationKey")?,
            key("_extinctDurationKey")?,
            key("_coolDownDurationKey")?,
        ])))
    }),
    ("Torappu.Battle.ToggleTile", |r| {
        let mut tile = None;
        r.below("_toggleOptions", &mut |o| {
            let high = o.whole("heightType")?;
            let pass = o.whole("passableMask")?;
            if !(0..=3).contains(&pass) {
                return Err(o.reject("passableMask", Data("require MotionMask")));
            }
            tile = Some(Toggle {
                build: o.whole("buildableType")?,
                pass: pass as u8,
                advanced: o.whole("advancedBuildMask")?,
                obstacle: o.truth("overrideObstacleLikeMoveCost")?,
                high: o.truth("forceSetHeightType")?.then_some(high == 1),
            });
            Ok(())
        })?;
        Ok(Arc::new(tile.unwrap()))
    }),
];
