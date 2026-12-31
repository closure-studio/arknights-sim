use super::{Hole, Plain, TileClass};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, Fp, InstanceId, Listener, ObjectPtr, PeriodicTicker,
    PlayerSide, TargetOptions,
};
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::{GridPosition as Grid, map::MotionMode};
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Fixed;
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
struct QuickSand;
impl TileClass for QuickSand {
    // 298C588–610: overwrite live cost after dynamic initialization, not the restore point.
    fn init(&self, b: &mut B, g: Grid) {
        let mut tile = b.tile(g).clone();
        tile.cost = self.move_cost(true);
        b.try_tile(g, tile, true);
    }
    fn is_fixed_dynamic(&self) -> bool {
        true
    }
    fn accepts_switch(&self, b: &B, g: Grid, id: InstanceId) -> bool {
        Fixed.accepts_switch(b, g, id)
    }
}

pub(crate) const EXTRA: &str = "Torappu.Battle.DynamicBuffTileWithExtraOptions";
#[derive(Debug)]
struct Extra {
    obstacle: bool,
    trench: bool,
    mask: i32,
}
impl TileClass for Extra {
    // 298DE04, 298C7C0: preprocess before Tile.Init copies the restore point (2986BFC).
    fn preprocess(&self, tile: &mut crate::stage::Tile) {
        tile.cost = self.move_cost(self.obstacle);
        tile.trench = self.trench;
        tile.conditions = self.mask;
    }
}

#[derive(Debug)]
struct Reset {
    excluded: Vec<String>,
    options: bool,
    mode: bool,
}
#[derive(Clone)]
struct ResetState {
    origin: Option<usize>,
    excluded: std::collections::HashSet<InstanceId>,
}
/// ResetTileWhenCharacterLeave.AddExcludeCharacter (29851CC), returning whether the tile has the component.
pub(crate) fn add_exclude_character(b: &mut B, g: Grid, id: InstanceId) -> bool {
    let Some(state) = b.cell_state(g).find_mut::<ResetState>() else {
        return false;
    };
    state.excluded.insert(id);
    true
}
impl TileClass for Reset {
    // 2984D48 / 298ADE4: remember the initial mode, not the board on departure.
    fn init(&self, b: &mut B, g: Grid) {
        let t = b.tile(g);
        let origin = t
            .terrain
            .as_ref()
            .filter(|d| d.groups.len() > 1)
            .map(|d| t.class.initial_mode(t, d.mode));
        b.cell_state(g).add(ResetState {
            origin,
            excluded: Default::default(),
        });
    }
    // 29851CC / 2985354: repeated requests are not reference counted.
    fn exclude_from_reset(&self, b: &mut B, g: Grid, id: InstanceId, add: bool) {
        let excluded = &mut b.cell_state(g).get_mut::<ResetState>().excluded;
        if add {
            excluded.insert(id);
        } else {
            excluded.remove(&id);
        }
    }
    // 2984E18 / 2985078: the departing character is still in the build slots.
    fn crossing(&self, b: &mut B, g: Grid, id: InstanceId, entered: bool) {
        if entered
            || !b.is_character(id)
            || self.excluded.iter().any(|key| key == b.unit_key(id))
            || b.occupants(g).nth(1).is_some()
        {
            return;
        }
        if b.cell_state(g).get_mut::<ResetState>().excluded.remove(&id) {
            return;
        }
        if self.options {
            b.restore_tile(g);
        }
        if let Some(origin) = b.cell(g).get::<ResetState>().origin.filter(|_| self.mode) {
            b.switch_tile(g, origin);
        }
    }
}

#[derive(Debug)]
struct Woodrd;
impl Woodrd {
    // 298E634–690 / 298EA5C–AC8. FallDown checks the current motion and root.
    fn fall(b: &mut B, g: Grid, id: InstanceId) {
        let mode = if super::buff(b, id, "lpeopl_fly_a[mark]") {
            MotionMode::Fly
        } else {
            MotionMode::Walk
        };
        b.fall_down(id, g, mode);
    }
}
impl TileClass for Woodrd {
    // 298E2EC, 298E254.
    fn hole_like(&self, b: &B, g: Grid) -> bool {
        b.tile_mode(g) == Some(0)
    }
    // 298DF04–E0CC: only initialization overwrites the live options.
    fn init(&self, b: &mut B, g: Grid) {
        if b.tile(g).board.int("dynamic").unwrap_or(0) == 0 {
            self.switched(b, g, 0);
        }
        let hole = self.hole_like(b, g);
        let mut tile = b.tile(g).clone();
        tile.conditions = if hole { 32 } else { 1 };
        tile.cost = self.move_cost(hole);
        b.try_tile(g, tile, true);
    }
    // 298E830–948: keys are literals in the logger, not the current prefab key.
    fn switched(&self, b: &mut B, _: Grid, mode: usize) {
        let key = match mode {
            0 => "SIMPLE,tile_woodrd,born",
            8 => "SIMPLE,tile_woodrd,killed",
            _ => return,
        };
        crate::parts::node::log::add(b, key.into(), 1);
    }
    fn triggerable(&self, b: &B, g: Grid, _: i32) -> bool {
        self.hole_like(b, g)
    }
    // 298E384–690: the base trigger has run; don't check mode again.
    fn trigger(&self, b: &mut B, g: Grid, _: i32) {
        let enemies = b.enemies_on(g).to_vec();
        for id in enemies {
            Self::fall(b, g, id);
        }
    }
    // 298E95C.
    fn entered(&self, b: &mut B, g: Grid, id: InstanceId) {
        if self.hole_like(b, g) {
            Self::fall(b, g, id);
        }
    }
}

#[derive(Debug)]
struct Height(f32);
impl TileClass for Height {
    // 2EF654C / 2EF65F0: 2986ED4 resets the base between import and init.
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
/// SwitchToOriginalIgniteMode 25BFD58 on every ReedTile, column by column (2AADAF8).
pub(crate) fn ignite_reeds(b: &mut B) {
    let mut tiles: Vec<Grid> = b.all_tiles().collect();
    tiles.sort_by_key(|at| at.col);
    for at in tiles {
        if b.cell(at).find::<Fire>().is_none() {
            continue;
        }
        // 25BFDEC: one that burns already only starts the time of its character again.
        if b.tile_mode(at) == Some(1) {
            b.cell_state(at).get_mut::<Fire>().0[1] = Fp::default();
        } else {
            b.switch_tile(at, 1);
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
#[derive(Debug)]
struct DirectionTile;
#[derive(Clone, Copy)]
struct TileDirection(u8);
impl TileClass for DirectionTile {
    // DirectionTile.Init 298C398; get_tileDirection 298C330.
    fn init(&self, b: &mut B, g: Grid) {
        let dir = b
            .tile(g)
            .board
            .text("direction")
            .and_then(|s| {
                ["up", "right", "down", "left"]
                    .iter()
                    .position(|d| s.eq_ignore_ascii_case(d))
            })
            .map_or(3, |i| i as u8);
        b.cell_state(g).add(TileDirection(dir));
    }
}
pub(crate) fn tile_direction(b: &B, g: Grid) -> Option<u8> {
    b.cell(g).find::<TileDirection>().map(|d| d.0)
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
    ("Torappu.Battle.ResetTileWhenCharacterLeave", |r| {
        Ok(Arc::new(Reset {
            excluded: r.words("_excludeKeys")?,
            options: r.truth("_resetTileOptions")?,
            mode: r.truth("_resetTileMode")?,
        }))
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
// Local references are resolved by stage::prefab::tile with the full hierarchy.
fn needs_hierarchy(r: &mut dyn Fields) -> Result<Arc<dyn TileClass>> {
    Err(r.reject("component", Data("require the tile hierarchy")))
}
pub(crate) const TILES: &[(&str, New)] = &[
    (super::trigger::CAST, needs_hierarchy),
    (super::trigger::CREEP, needs_hierarchy),
    (super::trigger::BUTTON, needs_hierarchy),
    (super::ice::CORNER, needs_hierarchy),
    ("Torappu.Battle.IceTile", |_| {
        Ok(Arc::new(super::ice::Ice(None)))
    }),
    ("Torappu.Battle.Tile", |_| Ok(Arc::new(Plain))),
    ("Torappu.Battle.DirectionTile", |_| {
        Ok(Arc::new(DirectionTile))
    }),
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
    (EXTRA, |r| {
        Ok(Arc::new(Extra {
            obstacle: r.truth("_isObstacleLike")?,
            trench: r.member(
                "_pathCostCategory",
                &[("None", 0), ("Trench", 1)],
                Data("require a tile path cost category"),
            )? == 1,
            mask: r.mask("_advancedBuildableMask", super::ADVANCED)?,
        }))
    }),
    ("Torappu.Battle.DynamicBuffWoodrdTile", |_| {
        Ok(Arc::new(Woodrd))
    }),
    ("Torappu.Battle.DynamicBuffQuickSandTile", |_| {
        Ok(Arc::new(QuickSand))
    }),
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
