//! The classes of ranges (chapter 20 of P5_BATTLE_FRAMEWORK.md).
use crate::engine::{
    Ask, BattleController, Fp, InstanceId, MOST, Range, RangeClass, RangeOptions, RangeTable, Shape,
};
use crate::math::{EPS, Vec2, round_int};
use crate::read::{Fields, Result};
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use std::sync::Arc;

mod cross_tile_range;
pub(in crate::parts) use cross_tile_range::{cross, cross_distance};
mod composed;
pub(in crate::parts) use composed::{composed, is_composed, link};
mod continuous;
pub(in crate::parts) use continuous::continuous;
mod foam;
pub(in crate::parts) use foam::foam;
mod line;
pub(in crate::parts) use line::line;
mod polygon;
pub(in crate::parts) use polygon::{enclose, polygon};

#[derive(Debug)]
struct Dminon(bool);
pub(in crate::parts) fn dminon(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Dminon(f.truth("_includeAnchorItself")?)))
}
impl Dminon {
    fn add(
        &self,
        b: &mut BattleController,
        r: &crate::engine::RangeRef,
        id: InstanceId,
        at: GridPosition,
        key: &str,
    ) -> bool {
        let mut tiles = b.grid_range(r).grids.to_vec();
        let initial = tiles.len();
        let mut add = |tile| {
            if b.on_map(tile) && !tiles.contains(&tile) {
                tiles.push(tile);
            }
        };
        if self.0 {
            add(at);
        }
        if !key.is_empty() && b.game().unwrap().run.ranges.contains_key(key) {
            for tile in b.footprint(key, at, b.unit(id).direction) {
                add(tile);
            }
        }
        if tiles.len() == initial {
            return false;
        }
        b.range_mut(r).grids = tiles.into();
        true
    }
    fn rebuild(b: &mut BattleController, r: &crate::engine::RangeRef, id: InstanceId) {
        let origin = b.grid(id);
        let range = b.grid_range(r);
        let dir = b.range_direction(range);
        let offsets = range
            .grids
            .iter()
            .map(|g| {
                let (x, y) = crate::engine::turned_up(
                    ((g.col - origin.col) as f32, (g.row - origin.row) as f32),
                    dir,
                );
                GridPosition {
                    row: y as i32,
                    col: x as i32,
                }
            })
            .collect();
        b.range_mut(r).shapes = crate::engine::RangeRow::new(offsets).boxes.to_vec();
    }
}
impl RangeClass for Dminon {
    fn init(&self, r: &mut Range, opts: &RangeOptions, _: &RangeTable) {
        r.loaded = opts.id.clone();
        r.grids = Arc::default();
    }
    fn initialized(&self, b: &mut BattleController, r: &crate::engine::RangeRef, id: InstanceId) {
        use crate::engine::{BattleEvent::CharacterDirectionChanged, Listener, UnitEvent};
        if !b.is_character(id) {
            return;
        }
        if let Some(key) = b.grid_range(r).loaded.clone().filter(|k| !k.is_empty()) {
            self.add(b, r, id, b.grid(id), &key);
        }
        Self::rebuild(b, r, id);
        if b.grid_range(r).listening || b.unit(id).dummy {
            return;
        }
        b.range_mut(r).listening = true;
        let live = r.clone();
        let change: Listener = Arc::new(move |b, (who, _)| {
            if who == Some(id) {
                Self::rebuild(b, &live, id);
                b.range_changed(id);
            }
        });
        b.events.listen(CharacterDirectionChanged, false, &change);
        let live = r.clone();
        let finish: Listener = Arc::new(move |b, _| {
            b.events.forget(CharacterDirectionChanged, &change);
            b.range_mut(&live).listening = false;
        });
        b.unit_mut(id)
            .events
            .listen(UnitEvent::Finish, true, &finish);
    }
    fn use_origin(&self) -> bool {
        false
    }
    fn update_options(
        &self,
        b: &mut BattleController,
        r: &crate::engine::RangeRef,
        _: &RangeOptions,
    ) {
        if let Some(id) = b.grid_range(r).owner.lock(b) {
            Self::rebuild(b, r, id);
        }
    }
    fn add_pattern(
        &self,
        b: &mut BattleController,
        r: &crate::engine::RangeRef,
        at: GridPosition,
        key: &str,
    ) -> bool {
        let Some(id) = b.grid_range(r).owner.lock(b) else {
            return false;
        };
        if self.add(b, r, id, at, key) {
            Self::rebuild(b, r, id);
            b.range_changed(id);
        }
        true
    }
    fn find_tiles(&self, _: &BattleController, r: &Range, _: Vec2) -> Vec<GridPosition> {
        r.grids.to_vec()
    }
}

/// The classes of ranges use the colliders of their own object first.
#[derive(Debug, Default)]
pub(crate) struct Colliders {
    pub validators: [Option<crate::engine::Validator>; 2],
    pub shapes: Vec<Shape>,
    /// The offset of the first one, if it is a circle, which only a LiteCircleRange counts.
    pub offset: Vec2,
    /// Whether nothing scales or turns that object.
    pub plain: bool,
}

/// Reads the fields of the class of a range.
pub(crate) type RangeReader = fn(&mut dyn Fields, Colliders) -> Result<Arc<dyn RangeClass>>;

/// UpdateExtend 2AB0130: each box, whatever overlaps it, grows by whole tiles at its front end alone.
fn extended(shapes: &[Shape], extend: Fp) -> Vec<Shape> {
    let more = round_int(extend.as_float()) as f32;
    let grown = shapes.iter().map(|shape| match *shape {
        Shape::Box { center, size } => {
            let height = (size.1 + more).max(0.);
            Shape::Box {
                center: (center.0, center.1 + (height - size.1) * 0.5),
                size: (size.0, height),
            }
        }
        circle => circle,
    });
    grown.collect()
}

/// PhysicsRange, for its colliders as they are.
#[derive(Debug)]
struct Physics {
    own: Vec<Shape>,
    extendable: bool,
}

pub(in crate::parts) fn physics(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Physics {
        extendable: f.truth("_extendable")?,
        own: own.shapes,
    }))
}

/// The colliders of an aura without a range, which nothing extends (306FD80).
pub(crate) fn bare(own: Colliders) -> Arc<dyn RangeClass> {
    Arc::new(Physics {
        extendable: false,
        own: own.shapes,
    })
}

impl RangeClass for Physics {
    fn init(&self, range: &mut Range, _: &RangeOptions, _: &RangeTable) {
        if range.origin.is_none() {
            range.origin = Some(self.own.clone());
            range.shapes = self.own.clone();
        }
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.extendable.then(|| extended(shapes, extend))
    }
}

/// EntityLocateRange, whose colliders say on which tiles a big enemy stands. It finds no target and grows for
/// nobody (2AA616C, 2AA61EC).
#[derive(Debug)]
struct Locate(Vec<Shape>);

pub(in crate::parts) fn locate(_: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Locate(own.shapes)))
}

impl RangeClass for Locate {
    // 2AA629C calls FindTiles without moving the range first.
    fn find_tiles(&self, battle: &BattleController, range: &Range, at: Vec2) -> Vec<GridPosition> {
        if !range.shapes.is_empty() {
            battle.sync_colliders();
        }
        range.tiles(battle, at)
    }
    fn init(&self, range: &mut Range, _: &RangeOptions, _: &RangeTable) {
        range.shapes.clone_from(&self.0);
    }
    fn find_targets(
        &self,
        _: &mut BattleController,
        _: &Range,
        _: Vec2,
        _: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        None
    }
}

/// AutoLoadBoxRange, for the tiles of a range of the table, and ConstBoxRange, which names it itself.
#[derive(Debug)]
struct Boxes {
    /// `_rangeId` of a ConstBoxRange.
    id: Option<Arc<str>>,
    extra: Option<String>,
    /// Without a known range its own colliders stay (2A942E8).
    own: Vec<Shape>,
    extendable: bool,
}

pub(in crate::parts) fn boxes(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Boxes {
        extendable: f.truth("_extendable")?,
        id: None,
        extra: None,
        own: own.shapes,
    }))
}

pub(in crate::parts) fn extra_boxes(
    f: &mut dyn Fields,
    own: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Boxes {
        extendable: f.truth("_extendable")?,
        id: None,
        extra: f.word("_extraRangeId")?.filter(|s| !s.is_empty()),
        own: own.shapes,
    }))
}

pub(in crate::parts) fn const_boxes(
    f: &mut dyn Fields,
    own: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    let id = f.word("_rangeId");
    Ok(Arc::new(Boxes {
        extendable: f.truth("_extendable")?,
        id: Some(id?.unwrap_or_default().into()),
        extra: None,
        own: own.shapes,
    }))
}

impl RangeClass for Boxes {
    /// InitColliderIfNotByRangeId 2A93CE8.
    fn init(&self, range: &mut Range, options: &RangeOptions, table: &RangeTable) {
        let id = self.id.as_ref().or(options.id.as_ref());
        let id = id.filter(|id| !id.is_empty());
        if range.origin.is_some() && (id.is_none() || id == range.loaded.as_ref()) {
            return;
        }
        let row = id.and_then(|id| table.get(&**id));
        // 2A9955C / 2A99690: append distinct extra boxes in range order.
        let shapes = if let Some(extra) = self
            .extra
            .as_deref()
            .filter(|&x| Some(x) != id.map(AsRef::as_ref))
        {
            let mut boxes = row.map_or_else(Vec::new, |row| row.boxes.to_vec());
            if let Some(other) = table.get(extra) {
                boxes.extend_from_slice(&other.boxes);
            }
            boxes
        } else {
            row.map_or(&*self.own, |row| &row.boxes).to_vec()
        };
        range.origin = Some(shapes.clone());
        range.shapes = shapes;
        range.loaded = id.cloned();
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.extendable.then(|| extended(shapes, extend))
    }
}

#[derive(Debug)]
struct CarnivalBoxes {
    env: String,
    extendable: bool,
}

pub(in crate::parts) fn carnival(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    let env = f.word("_envSystemKey")?.ok_or_else(|| {
        f.reject(
            "_envSystemKey",
            crate::read::Rule::Data("require the carnival environment"),
        )
    })?;
    Ok(Arc::new(CarnivalBoxes {
        env,
        extendable: f.truth("_extendable")?,
    }))
}
impl RangeClass for CarnivalBoxes {
    // 2A93B9C/BC8, 2A93FAC–941A0: the manager's named range takes precedence over its pattern.
    fn initialized(&self, b: &mut BattleController, r: &crate::engine::RangeRef, _: InstanceId) {
        let Some(s) = b
            .env(&self.env)
            .and_then(|e| e.find::<crate::parts::env::carnival::State>())
        else {
            return;
        };
        let id = s.range.as_deref().unwrap_or("");
        let row = if id.is_empty() {
            Some(&s.pattern)
        } else {
            b.game().unwrap().run.ranges.get(id)
        };
        let shapes = row.map_or_else(Vec::new, |r| r.boxes.to_vec());
        // 2A93FD0/94094: even the anonymous pattern installs generated box fixtures.
        let options = RangeOptions {
            id: Some(id.into()),
            radius: -1.,
        };
        let own = b.range_mut(r);
        own.loaded = options.id.clone();
        own.origin = Some(shapes.clone());
        own.shapes = shapes;
        b.update_range_options(r, &options);
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.extendable.then(|| extended(shapes, extend))
    }
}

/// CircleRange, whose first collider has the radius of the ability.
#[derive(Debug)]
struct Circle {
    own: Colliders,
    /// `_scaleble`: that radius is a factor of its own.
    factor: bool,
    extendable: bool,
}

impl Circle {
    fn read(f: &mut dyn Fields, own: Colliders) -> Result<Self> {
        let (factor, extendable) = (f.truth("_scaleble"), f.truth("_extendable"));
        Ok(Self {
            own,
            factor: factor?,
            extendable: extendable?,
        })
    }

    /// InitCollidersIfNot 2A9BA08. Without a circle first (2A9B6C0) no radius counts. One that takes an
    /// extension has the first radius that it is given as its own from then on.
    fn make(&self, range: &mut Range, options: &RangeOptions) {
        let first = range.origin.is_none();
        let origin = range.origin.get_or_insert_with(|| self.own.shapes.clone());
        range.shapes.clone_from(origin);
        let own = origin.first_mut().zip(range.shapes.first_mut());
        if let Some((Shape::Circle { radius: own, .. }, Shape::Circle { radius, .. })) = own {
            let given = match options.radius {
                unset if unset < 0. => *own,
                factor if self.factor => *own * factor,
                whole => whole,
            };
            *radius = given;
            if first && self.extendable {
                *own = given;
            }
        }
    }

    /// UpdateExtend 2A9B880, which does not round.
    fn grown(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        let mut shapes = self.extendable.then(|| shapes.to_vec())?;
        if let Some(Shape::Circle { radius, .. }) = shapes.first_mut() {
            *radius += extend.as_float();
        }
        Some(shapes)
    }
}

pub(in crate::parts) fn circle(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Circle::read(f, own)?))
}

impl RangeClass for Circle {
    fn init(&self, range: &mut Range, options: &RangeOptions, _: &RangeTable) {
        self.make(range, options);
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.grown(shapes, extend)
    }
}

/// LiteCircleRange 2AAAA44: the units in the order of their table, by the distance alone, and without a limit.
#[derive(Debug)]
struct LiteCircle {
    own: Circle,
    /// `_useTTree`: it looks through the dynamic trees, in whose order it then finds them (2AAB0F4).
    tree: bool,
}

pub(in crate::parts) fn lite_circle(
    f: &mut dyn Fields,
    own: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(LiteCircle {
        tree: f.truth("_useTTree")?,
        own: Circle::read(f, own)?,
    }))
}

impl RangeClass for LiteCircle {
    fn init(&self, range: &mut Range, options: &RangeOptions, _: &RangeTable) {
        self.own.make(range, options);
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.own.grown(shapes, extend)
    }
    fn find_targets(
        &self,
        battle: &mut BattleController,
        range: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let Some(Shape::Circle { radius, .. }) =
            range.projected(battle.range_direction(range)).next()
        else {
            return Some(Vec::new());
        };
        let own = Fp::from_float(radius);
        let offset = self.own.own.offset;
        let (x, y) = (at.0 + offset.0, at.1 + offset.1);
        let mut found = match self.tree {
            true => battle.query_square((x, y), radius),
            false => battle.tables().all().to_vec(),
        };
        found.retain(|&id| {
            let [a, b, _] = battle.root_position(id);
            let body = battle.unit(id).body.as_ref();
            let body = body.expect("a run with a squad loads every body").radius;
            // MathUtil.CheckDistance 99EBEC8.
            let reach = own + Fp::from_float(body);
            let square = Fp::from_float((x - a) * (x - a) + (y - b) * (y - b));
            battle.alive(id) && square <= reach * reach && ask.takes(battle, id)
        });
        Some(found)
    }
    /// LitePhysicsUtil.FindTilesInCircleByMapPos_DISPOSE 2AAA788, in columns from the left.
    fn find_tiles(&self, battle: &BattleController, range: &Range, at: Vec2) -> Vec<GridPosition> {
        let Some(&Shape::Circle { radius, .. }) = range.shapes.first() else {
            return Vec::new();
        };
        circle_tiles(battle, at, radius)
    }
}

pub(in crate::parts) fn circle_tiles(
    battle: &BattleController,
    at: Vec2,
    radius: f32,
) -> Vec<GridPosition> {
    let radius = radius.max(0.);
    let mut tiles: Vec<_> = battle.all_tiles().collect();
    tiles.retain(|tile| {
        let (x, y) = tile.center();
        let square = (x - at.0) * (x - at.0) + (y - at.1) * (y - at.1);
        square.sqrt() - radius <= EPS
    });
    tiles.sort_by_key(|tile| tile.col);
    tiles
}

/// GlobalRange 2AA91CC: every unit, in the order of their table.
#[derive(Debug)]
struct Global;

pub(in crate::parts) fn global(_: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Global))
}

impl RangeClass for Global {
    fn holds(&self, _: &BattleController, _: &Range, _: Vec2, _: Vec2) -> bool {
        true
    }
    fn find_targets(
        &self,
        battle: &mut BattleController,
        _: &Range,
        _: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let units = battle.tables().all().to_vec();
        let found = units
            .into_iter()
            .filter(|&id| battle.alive(id) && ask.takes(battle, id));
        Some(found.take(MOST).collect())
    }
    fn find_tiles(&self, battle: &BattleController, _: &Range, _: Vec2) -> Vec<GridPosition> {
        battle.all_tiles().collect()
    }
}

/// GridPositionRange 2AA25B4: who is registered on the tiles beside that of the query, tile after tile. It asks
/// neither whether they are alive nor whether it has them already, and has no limit.
#[derive(Debug)]
struct Grid(Vec<GridPosition>);

pub(in crate::parts) fn grid(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Grid(offsets(f, "_gridPositions")?)))
}
fn offsets(f: &mut dyn Fields, list: &'static str) -> Result<Vec<GridPosition>> {
    let mut tiles = Vec::new();
    f.each(list, &mut |tile| {
        let (row, col) = (tile.whole("row"), tile.whole("col"));
        tiles.push(GridPosition {
            row: row?,
            col: col?,
        });
        Ok(())
    })?;
    Ok(tiles)
}

#[derive(Debug)]
struct Demetr {
    offsets: Grid,
    options: Option<super::tile::Options>,
    /// Whether somebody could walk to its centre from there (_TileFitReachability 2AA1EFC).
    reachable: bool,
    empty: bool,
    row: String,
    col: String,
}
pub(in crate::parts) fn demetr(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    let mut options = None;
    if f.truth("_checkOptions")? {
        f.below("_options", &mut |fields| {
            options = Some(super::tile::Options::read(fields)?);
            Ok(())
        })?;
    } else {
        f.ignore(crate::read::Unused::Native, &["_options"]);
    }
    Ok(Arc::new(Demetr {
        offsets: Grid(offsets(f, "_gridPositions")?),
        options,
        reachable: f.truth("_checkReachability")?,
        empty: f.truth("_checkTileEmptyExceptOwnerAndToken")?,
        row: f.word("_locatedRowBBKey")?.unwrap_or_default(),
        col: f.word("_locatedColBBKey")?.unwrap_or_default(),
    }))
}
impl Demetr {
    fn center(&self, b: &BattleController, id: InstanceId) -> GridPosition {
        let board = &b.shared(id).board;
        match (board.int(&self.row), board.int(&self.col)) {
            (Some(row), Some(col)) if row != -1 && col != -1 => GridPosition { row, col },
            _ => b.character(id).tile,
        }
    }
}
impl RangeClass for Demetr {
    // OnInit 2AA0BF0 freezes the unfiltered list. Only the filters run again on a query.
    fn initialized(&self, b: &mut BattleController, r: &crate::engine::RangeRef, id: InstanceId) {
        if b.is_character(id) {
            let tiles = self
                .offsets
                .find_tiles(b, b.grid_range(r), self.center(b, id).center());
            b.update_grids(r, id, tiles);
        }
    }
    fn holds(&self, b: &BattleController, r: &Range, from: Vec2, at: Vec2) -> bool {
        self.find_tiles(b, r, from)
            .contains(&GridPosition::from_vector_position(at.0, at.1))
    }
    fn find_tiles(&self, b: &BattleController, r: &Range, _: Vec2) -> Vec<GridPosition> {
        let Some(id) = r.owner.lock(b).filter(|&id| b.is_character(id)) else {
            return vec![];
        };
        let center = self.center(b, id);
        let token = (!b.unit(id).dummy)
            .then(|| b.token_or_host(id).next())
            .flatten()
            .filter(|&x| b.alive(x));
        let mut tiles = r.grids.to_vec();
        tiles.retain(|&g| {
            self.options.as_ref().is_none_or(|o| o.accepts(b, g))
                && (!self.reachable || b.stage().reachable(MotionMode::Walk, g, center, true))
                && (!self.empty || b.bottom(g).is_none_or(|x| x == id || Some(x) == token))
        });
        tiles
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        r: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        Some(on_tiles(b, self.find_tiles(b, r, at), ask))
    }
}

/// m_dirChangeTimes and m_extendTimes of each AphrisRange of a unit: a pair for each tile of its path.
#[derive(Clone, Default)]
struct Paths(Vec<(crate::engine::RangeRef, Vec<(i32, i32)>)>);
/// The AphrisRange of the selector of an ability: _GetAphrisRange 30B8DAC, 325CD5C.
pub(in crate::parts) fn aphris_path(
    b: &BattleController,
    a: &crate::entity::AbilityRef,
) -> Option<crate::engine::RangeRef> {
    let range = b.selector(&b.ability_selector(a)?).range.clone()?;
    counts(b, &range).is_some().then_some(range)
}
fn counts<'a>(b: &'a BattleController, r: &crate::engine::RangeRef) -> Option<&'a [(i32, i32)]> {
    let id = b.grid_range(r).owner.lock(b)?;
    let paths = b.unit(id).own.find::<Paths>()?;
    let (_, path) = paths.0.iter().find(|(range, _)| range == r)?;
    Some(path)
}
/// The most turns on the path (30B8CA0).
pub(in crate::parts) fn aphris_turns(b: &BattleController, r: &crate::engine::RangeRef) -> i32 {
    let turns = counts(b, r).unwrap_or_default().iter().map(|n| n.0);
    turns.max().unwrap_or(0)
}
/// TryGetGridIndex 2A9799C, and how often the path has turned and grown before that tile. Of several tiles the last
/// one counts.
pub(in crate::parts) fn aphris_place(
    b: &BattleController,
    r: &crate::engine::RangeRef,
    target: InstanceId,
) -> Option<(usize, (i32, i32))> {
    let tiles = tiles_of(b, target);
    let index = b
        .grid_range(r)
        .grids
        .iter()
        .rposition(|g| tiles.contains(g))?;
    Some((index, *counts(b, r)?.get(index)?))
}
/// Where CheckTargetIn 2A9588C and TryGetGridIndex look for a target.
fn tiles_of(b: &BattleController, target: InstanceId) -> Vec<GridPosition> {
    if b.is_enemy(target) {
        // 2A95A88, 2A97C10: gridPosition, which one that has just died still has.
        std::iter::once(b.grid(target))
            .chain(b.enemy(target).sub_tiles.iter().copied())
            .collect()
    } else if b.character(target).build_condition.extra_range.is_some() {
        b.character(target).occupied.to_vec()
    } else {
        vec![b.character(target).tile]
    }
}

#[derive(Debug)]
struct Aphris {
    infinite: bool,
    extendable: bool,
    length: i32,
    key: String,
    validators: [Option<crate::engine::Validator>; 2],
}
pub(in crate::parts) fn aphris(f: &mut dyn Fields, own: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Aphris {
        infinite: f.truth("_infinite")?,
        extendable: f.truth("_extendable")?,
        length: f.whole("_extendLengthEveryValidateChar")?,
        key: f.word("_extendLengthBbKey")?.unwrap_or_default(),
        validators: own.validators,
    }))
}
impl RangeClass for Aphris {
    fn init(&self, r: &mut Range, options: &RangeOptions, _: &RangeTable) {
        r.loaded = options.id.clone();
    }
    fn set_board(&self, r: &mut Range, board: &crate::engine::Blackboard) {
        r.grid_board = Some(Arc::new(board.clone()));
    }
    // 2A96714: stop before revisiting a cell. Turning is independent of granting extra length.
    fn refresh(
        &self,
        b: &mut BattleController,
        r: &crate::engine::RangeRef,
        id: InstanceId,
        extend: Fp,
    ) {
        let range = b.grid_range(r);
        let board = range.grid_board.as_ref().unwrap();
        let mut left = range
            .loaded
            .as_ref()
            .and_then(|key| b.game()?.run.ranges.get(key.as_ref()))
            .map_or(0, |row| row.tiles.len() as i32);
        if self.extendable {
            left += extend.as_int();
        }
        let extra = board.int(&self.key).unwrap_or(self.length).max(0);
        let mut checks = Vec::new();
        for v in self.validators.iter().flatten() {
            v.set_data(board, &mut checks);
        }
        let Some(mut grid) = b.root_tile(id) else {
            return;
        };
        let mut dir = b.unit(id).direction;
        let mut tiles = Vec::new();
        let (mut path, mut turned, mut extended) = (Vec::new(), 0, 0);
        while (self.infinite || left > 0) && b.on_map(grid) && !tiles.contains(&grid) {
            tiles.push(grid);
            path.push((turned, extended));
            let (x, y) = crate::engine::turned_up((0., 1.), (4 - dir) % 4);
            grid.row += y as i32;
            grid.col += x as i32;
            left -= 1;
            if !self.infinite && left <= 0 || tiles.contains(&grid) {
                break;
            }
            let (Some(next), Some(v)) = (b.bottom(grid), &self.validators[0]) else {
                continue;
            };
            let bind =
                |b: &BattleController, data| Some(crate::engine::TargetOptions::bind(data, b, id));
            if !b.alive(next) || !b.checks_take(v, &mut checks, &bind, Some(id), next, false) {
                continue;
            }
            if self.validators[1]
                .as_ref()
                .is_some_and(|v| b.checks_take(v, &mut checks, &bind, Some(id), next, false))
            {
                // 2A96EF8: an endless path counts it too.
                extended += 1;
                if !self.infinite {
                    left += extra;
                }
            }
            let turn = b.unit(next).direction;
            // 2A96F5C: turning back is no turn.
            turned += i32::from(turn != dir && turn != (dir + 2) % 4);
            dir = turn;
        }
        b.update_grids(r, id, tiles);
        let own = &mut b.unit_mut(id).own;
        if own.find::<Paths>().is_none() {
            own.add(Paths::default());
        }
        let paths = &mut own.get_mut::<Paths>().0;
        paths.retain(|(range, _)| range != r);
        paths.push((r.clone(), path));
    }
    fn holds(&self, _: &BattleController, r: &Range, _: Vec2, at: Vec2) -> bool {
        r.grids
            .contains(&GridPosition::from_vector_position(at.0, at.1))
    }
    fn contains_target(
        &self,
        b: &BattleController,
        r: &crate::engine::RangeRef,
        target: InstanceId,
    ) -> bool {
        let path = &b.grid_range(r).grids;
        tiles_of(b, target).iter().any(|g| path.contains(g))
    }
    fn find_tiles(&self, b: &BattleController, r: &Range, at: Vec2) -> Vec<GridPosition> {
        let start = GridPosition::from_vector_position(at.0, at.1);
        if r.owner.lock(b).and_then(|id| b.root_tile(id)) == Some(start) {
            r.grids.to_vec()
        } else {
            vec![]
        }
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        r: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let mut found = on_tiles(b, self.find_tiles(b, r, at), ask);
        let mut seen = std::collections::HashSet::new();
        found.retain(|id| seen.insert(*id));
        Some(found)
    }
}
fn on_tiles(b: &mut BattleController, tiles: Vec<GridPosition>, ask: &Ask<'_>) -> Vec<InstanceId> {
    let mut found = Vec::new();
    for tile in tiles {
        found.extend(b.units_on(tile).into_iter().filter(|&id| ask.takes(b, id)));
    }
    found
}

impl RangeClass for Grid {
    fn holds(&self, b: &BattleController, r: &Range, from: Vec2, at: Vec2) -> bool {
        let root = GridPosition::from_vector_position(from.0, from.1);
        let target = GridPosition::from_vector_position(at.0, at.1);
        let (x, y) = crate::engine::turned_up(
            (
                (target.col - root.col) as f32,
                (target.row - root.row) as f32,
            ),
            b.range_direction(r),
        );
        self.0.contains(&GridPosition {
            row: y as i32,
            col: x as i32,
        })
    }
    fn find_targets(
        &self,
        battle: &mut BattleController,
        range: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        Some(on_tiles(battle, self.find_tiles(battle, range, at), ask))
    }
    fn find_tiles(&self, battle: &BattleController, _: &Range, at: Vec2) -> Vec<GridPosition> {
        let from = GridPosition::from_vector_position(at.0, at.1);
        let tiles = self.0.iter().map(|to| GridPosition {
            row: from.row + to.row,
            col: from.col + to.col,
        });
        tiles.filter(|&tile| battle.on_map(tile)).collect()
    }
}

/// EmptyRange 2AA5C48.
#[derive(Debug)]
struct Empty;

pub(in crate::parts) fn empty(_: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Empty))
}

impl RangeClass for Empty {
    fn find_targets(
        &self,
        _: &mut BattleController,
        _: &Range,
        _: Vec2,
        _: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        None
    }
    fn find_tiles(&self, _: &BattleController, _: &Range, _: Vec2) -> Vec<GridPosition> {
        Vec::new()
    }
}
