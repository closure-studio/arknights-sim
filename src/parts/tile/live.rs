use super::{Hole, Plain, TileClass};
use crate::engine::{BattleController as B, InstanceId, ObjectPtr, TargetOptions};
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
struct Fixed;
impl TileClass for Fixed {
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
pub(crate) const BEHAVIOURS: &[(&str, New)] = &[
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
pub(crate) const TILES: &[(&str, New)] = &[
    ("Torappu.Battle.Tile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.HoleTile", |_| Ok(Arc::new(Hole))),
    ("Torappu.Battle.UpdateableBuffTile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.DynamicBuffTile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.DynamicBuffTileFixed", |_| {
        Ok(Arc::new(Fixed))
    }),
    ("ReedTile", |_| Ok(Arc::new(Plain))),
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
