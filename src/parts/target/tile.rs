//! TileSelector: which tiles a trigger asks for, and the kinds of filter that shorten them.
use crate::engine::{
    BattleController, BattleEvent, Blackboard, Fp, Given, Listener, Selector, SelectorClass,
    SelectorRef, TileFilter, UnitEvent,
};
use crate::parts::tile_filters;
use crate::read::Rule::{Levels, Scope};
use crate::read::{Fields, Result, Unused};
use crate::stage::{GridPosition, Tile};
use std::sync::Arc;

/// The most without a limit (2B2C8E8).
const MOST: i32 = 256;
/// SharedConsts.SPAWN_ON_TILE_BLACKLIST (99E0FD0).
const BLACKLIST: [&str; 4] = ["tile_start", "tile_end", "tile_telin", "tile_telout"];

/// ALL: it leaves the tiles as they are (2B2EA14).
pub(in crate::parts) fn all(_: &mut BattleController, _: &SelectorRef, _: &mut Vec<GridPosition>) {}

/// TileSelector.Options, as far as a tile here has what they ask for.
#[derive(Debug)]
struct Options {
    cost: Option<(i32, i32)>,
    /// `buildableType` and `allowNoneBuildableType`, and the same of the passable mask.
    buildable: (i32, bool),
    passable: (i32, bool),
    /// `checkBuildableOrPassable`: one of the two is enough.
    either: bool,
    /// `advancedBuildableMask` and `advancedBuildableMaskExcept`, unless `allowAllAdvancedBuildableMask`.
    conditions: Option<(i32, bool)>,
    /// `heightType`, if `checkHeightType`: whether it is highland.
    height: Option<i32>,
    /// `tileTypesMask` and `exceptTileTypes`, if `checkTileTypes`.
    kinds: Option<(i32, bool)>,
}

impl Options {
    fn read(f: &mut dyn Fields) -> Result<Self> {
        let buildable = (f.whole("buildableType"), f.truth("allowNoneBuildableType"));
        let passable = (f.whole("passableMask"), f.truth("allowNonePassableMask"));
        let either = f.truth("checkBuildableOrPassable");
        let all = f.truth("allowAllAdvancedBuildableMask");
        let conditions = f.whole("advancedBuildableMask");
        let except = f.truth("advancedBuildableMaskExcept");
        let (asks_height, height) = (f.truth("checkHeightType"), f.whole("heightType"));
        let (asks_kinds, kinds) = (f.truth("checkTileTypes"), f.whole("tileTypesMask"));
        let except_kinds = f.truth("exceptTileTypes");
        let cost = if f.truth("checkTileMoveCost")? {
            Some((
                compare_type(f, "moveCostCompareType")?,
                f.whole("moveCostThreshold")?,
            ))
        } else {
            f.ignore(
                Unused::Native,
                &["moveCostCompareType", "moveCostThreshold"],
            );
            None
        };
        for name in [
            "checkTileMode",
            "checkExtraBuildableCheckers",
            "checkTileHidden",
        ] {
            if f.truth(name)? {
                return Err(f.reject(name, Levels("require 0: the special tiles come with P6")));
            }
        }
        f.ignore(Unused::Native, &["modeIndex"]);
        for name in ["allowedTileBlackboardKey", "excludeTileBlackboardKey"] {
            if f.word(name)?.is_some_and(|key| !key.is_empty()) {
                let rule = Levels("require an empty string: the boards of tiles come with P6");
                return Err(f.reject(name, rule));
            }
        }
        let (conditions, except) = (conditions?, except?);
        let (height, kinds) = (height?, (kinds?, except_kinds?));
        Ok(Self {
            cost,
            buildable: (buildable.0?, buildable.1?),
            passable: (passable.0?, passable.1?),
            either: either?,
            conditions: (!all?).then_some((conditions, except)),
            height: asks_height?.then_some(height),
            kinds: asks_kinds?.then_some(kinds),
        })
    }

    /// Verify 2B2D1E4.
    fn verify(&self, tile: &Tile) -> bool {
        let shares = |own: i32, mask: i32| mask & own == mask || mask & own > 0;
        let admits = |own: i32, (mask, none): (i32, bool)| none && own == 0 || shares(own, mask);
        let (buildable, passable) = (
            admits(tile.buildable, self.buildable),
            admits(tile.passable.into(), self.passable),
        );
        let place = match self.either {
            true => buildable || passable,
            false => buildable && passable,
        };
        let condition = |(mask, except): (i32, bool)| shares(tile.conditions, mask) != except;
        let kind = |(mask, except): (i32, bool)| (mask & tile.kinds > 0) != except;
        let cost = if tile.key.as_ref() == "tile_hole" {
            1_000_000
        } else {
            1
        };
        place
            && self
                .cost
                .is_none_or(|(op, value)| compare(Fp::from(cost), op, Fp::from(value)))
            && self.conditions.is_none_or(condition)
            && self
                .height
                .is_none_or(|height| height == i32::from(tile.highland))
            && self.kinds.is_none_or(kind)
    }
}

/// TileSelector.
#[derive(Debug)]
struct Tiles {
    cover: Option<(i32, f32)>,
    options: Options,
    /// `_maxNum`, if `_limitTargetNum`, or 256.
    most: i32,
    filter: &'static TileFilter,
    /// Unless `_ignoreBlackList`.
    blacklist: bool,
    excludes_own: bool,
    /// `_alwaysRandomInTheEnd`.
    shuffles: bool,
    ignores_hit_range: bool,
}

fn compare_type(f: &mut dyn Fields, name: &'static str) -> Result<i32> {
    f.member(
        name,
        &[("LT", 0), ("LE", 1), ("GT", 2), ("GE", 3), ("EQUALS", 4)],
        Scope("require a comparison"),
    )
}
fn compare(x: Fp, op: i32, y: Fp) -> bool {
    match op {
        0 => x.below(y),
        1 => !x.above(y),
        2 => x.above(y),
        3 => !x.below(y),
        _ => x.near(y),
    }
}
pub(in crate::parts) fn coverage(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let distance = f.real("_distToOwner")?;
    let op = compare_type(f, "_distToOwnerCompareType")?;
    read_tiles(f, Some((op, distance)))
}
pub(in crate::parts) fn tiles(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_tiles(f, None)
}
fn read_tiles(f: &mut dyn Fields, cover: Option<(i32, f32)>) -> Result<Arc<dyn SelectorClass>> {
    let mut options = None;
    f.below("_options", &mut |f| {
        options = Some(Options::read(f)?);
        Ok(())
    })?;
    let (limited, most) = (f.truth("_limitTargetNum"), f.whole("_maxNum"));
    let filter = f.whole("_filterType").and_then(|number| {
        let rule = "require 0: 7 comes with the summoned unit of T11, the other kinds with P6";
        tile_filters(number).ok_or_else(|| f.reject("_filterType", Scope(rule)))
    });
    let blacklist = f.truth("_ignoreBlackList");
    let excludes_own = f.truth("_excludeOwnerRootTile");
    let shuffles = f.truth("_alwaysRandomInTheEnd");
    let ignores_hit_range = f.truth("_ignoreHitRange");
    // _SortTiles.
    if f.truth("_alwaysSort")? {
        let rule = Scope("require 0: the kinds of order of tiles come with P6");
        return Err(f.reject("_alwaysSort", rule));
    }
    let mut more = 0;
    f.each("_extraFilterTypeList", &mut |_| {
        more += 1;
        Ok(())
    })?;
    if more > 0 {
        let rule = Scope("require an empty list: the other kinds of filter come with P6");
        return Err(f.reject("_extraFilterTypeList", rule));
    }
    // 2B3B3A4: neither the order nor the other kinds of filter ask for these.
    f.ignore(
        Unused::Native,
        &[
            "_tileOrTokenIdListPreferred",
            "_tileSortType",
            "_targetSide",
            "_targetMotion",
            "_targetCategory",
            "_needProfessionMask",
            "_checkUnitType",
            "_unitTypeMask",
            "_excludeAllCharacter",
            "_randomBeforeShrink",
            "_fixedDistance",
            "_blackboardKey",
            "_chrBuffKey",
            "_enemyBuffKey",
            "_distValue",
            "_distCompareType",
            "_enemyKeys",
            "_filterBlackboardKey",
            "_blackboardKeys",
            "_excludeCamouflagCharacter",
            "_checkTileHitRange",
            "_ownerRespawnSelfBuildCheckParams",
            "_ownerRespawnSelfIgnoreAdvancedBuildableMask",
        ],
    );
    let most = most?;
    Ok(Arc::new(Tiles {
        cover,
        options: options.expect("it has been read"),
        most: if limited? { most } else { MOST },
        filter: filter?,
        blacklist: !blacklist?,
        excludes_own: excludes_own?,
        shuffles: shuffles?,
        ignores_hit_range: ignores_hit_range?,
    }))
}

impl SelectorClass for Tiles {
    /// Reset 2B2C834 and SetData 2B39D8C.
    fn read_board(&self, board: &Blackboard) -> Given {
        let most = board.int("max_cnt").unwrap_or(self.most);
        Given {
            most: most.max(0) as usize,
            options: None,
            ratios: (
                self.cover
                    .map(|(_, d)| Fp::from_float(board.number("dist").unwrap_or(d))),
                None,
            ),
        }
    }
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        if self.cover.is_none() || b.selector(s).listening {
            return;
        }
        let Some(id) = b.selector(s).owner.lock(b) else {
            return;
        };
        b.selector_mut(s).listening = true;
        let me = s.clone();
        let dirty: Listener = Arc::new(move |b, _| b.selector_mut(&me).coverage = None);
        let events = [
            BattleEvent::UnitBorn,
            BattleEvent::UnitFinish,
            BattleEvent::RangeChanged,
        ];
        for event in events {
            b.events.listen(event, false, &dirty);
        }
        let me = s.clone();
        let finish: Listener = Arc::new(move |b, _| {
            for event in events {
                b.events.forget(event, &dirty);
            }
            b.selector_mut(&me).listening = false;
            b.selector_mut(&me).coverage = None;
        });
        b.unit_mut(id)
            .events
            .listen(UnitEvent::Finish, true, &finish);
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    /// ValidateTile 2B3BA80, which asks whether its own unit can be hit from there.
    fn validates_tile(&self, battle: &BattleController, own: &Selector, at: GridPosition) -> bool {
        let owner = own.owner.lock(battle);
        let near = |owner| self.ignores_hit_range || battle.in_hit_range(owner, at);
        owner.is_none_or(near) && self.options.verify(battle.tile(at))
    }
    /// OnPostFilter 2B3B3A4. It shuffles only if there are too many.
    fn post_filter_tiles(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<GridPosition>,
    ) {
        if self.blacklist {
            found.retain(|&at| !BLACKLIST.contains(&&*battle.tile(at).key));
        }
        let selector = battle.selector(own);
        let (most, owner) = (selector.given.most, selector.owner.lock(battle));
        if let Some(owner) = owner.filter(|_| self.excludes_own) {
            let own = battle.root_tile(owner);
            found.retain(|&at| at != own);
        }
        if let Some((op, _)) = self.cover {
            if let Some((id, dist)) = owner
                .zip(battle.selector(own).given.ratios.0)
                .filter(|(_, d)| d.above(Fp::from(0)))
            {
                let (x, y) = battle.ability_position(id);
                found.retain(|tile| {
                    let (u, v) = tile.center();
                    compare(
                        Fp::from_float(((x - u) * (x - u) + (y - v) * (y - v)).sqrt()),
                        op,
                        dist,
                    )
                });
            }
            if battle.selector(own).coverage.is_none() {
                let mut covered = Vec::new();
                for id in battle.aura_units() {
                    if !battle.is_enemy(id)
                        && battle.alive(id)
                        && battle.profession(id) & (127 | 512) != 0
                    {
                        covered.extend_from_slice(&battle.attack_range_tiles(id, false));
                    }
                }
                battle.selector_mut(own).coverage = Some(covered);
            }
            let covered = battle
                .selector(own)
                .coverage
                .as_ref()
                .expect("generated cover");
            let count = |tile: &GridPosition| covered.iter().filter(|v| *v == tile).count();
            if let Some(min) = found.iter().map(count).min() {
                found.retain(|t| count(t) == min);
            }
        } else {
            (self.filter.shorten)(battle, own, found);
        }
        if found.len() > most {
            if self.shuffles {
                let count = found.len();
                battle.random_imp().shuffle(found, count);
            }
            found.truncate(most);
        }
    }
}
