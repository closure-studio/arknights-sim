//! The ranges of a battle (chapter 20 of P5_BATTLE_FRAMEWORK.md): who and which tiles are within one.
use super::super::BattleController;
use super::{SelectorRef, TargetOptions};
use crate::engine::heap::Handle;
use crate::engine::{Blackboard, Fp, InstanceId, ObjectPtr};
use crate::entity::{Attribute, Frame, PartPath, Toucher};
use crate::math::{EPS, Vec2, within};
use crate::stage::GridPosition;
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) type RangeRef = Handle<Range>;

/// How many a query takes at most, and the length of the array for what one collider touches (2A9A938).
pub(crate) const MOST: usize = 128;

/// A collider around the point of a query, as it lies for a unit that faces up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Shape {
    Box { center: Vec2, size: Vec2 },
    Circle { center: Vec2, radius: f32 },
}

impl Shape {
    /// A box projects onto the two map axes; GetWorldRadius (2A99C00) uses the length of local X.
    pub(crate) fn in_frame(self, frame: Frame) -> Self {
        let [(a, b), (c, d)] = frame.axes;
        match self {
            Self::Box {
                center,
                size: (w, h),
            } => Self::Box {
                center: frame.place(center),
                size: (a.abs() * w + c.abs() * h, b.abs() * w + d.abs() * h),
            },
            Self::Circle { center, radius } => {
                let [x, y, z] = [a, b, frame.x_depth].map(|v| v * radius);
                Self::Circle {
                    center: frame.place(center),
                    radius: (x * x + y * y + z * z).sqrt(),
                }
            }
        }
    }

    /// Whether it overlaps a circle of this `radius` around `at`.
    pub(crate) fn touches(&self, at: Vec2, radius: f32) -> bool {
        let (x, y, reach) = match *self {
            Self::Circle {
                center,
                radius: own,
            } => (center.0 - at.0, center.1 - at.1, own + radius),
            Self::Box { center, size } => {
                let a = ((center.0 - at.0).abs() - size.0 / 2.).max(0.);
                let b = ((center.1 - at.1).abs() - size.1 / 2.).max(0.);
                (a, b, radius + crate::entity::SKIN)
            }
        };
        // b2Distance 587A5C/587AA0, b2TestOverlap 587680.
        (x * x + y * y).sqrt() - reach < 10. * f32::EPSILON
    }
    /// It as it lies for a unit that faces `direction`.
    pub(crate) fn turned(self, direction: u8) -> Self {
        let place = |at| turned_up(at, (4 - direction) % 4);
        match self {
            Self::Circle { center, radius } => Self::Circle {
                center: place(center),
                radius,
            },
            Self::Box { center, size } => Self::Box {
                center: place(center),
                size: if direction % 2 == 0 {
                    size
                } else {
                    (size.1, size.0)
                },
            },
        }
    }
    /// Project the body's local axes onto the physics plane, where the x axis can go up by `slant`. A box does not
    /// tell its slope.
    pub(crate) fn tilted(self, (across, along): Vec2, slant: f32) -> Self {
        match self {
            Self::Circle {
                center: (x, y),
                radius,
            } => Self::Circle {
                center: (x * across, x * slant + y * along),
                radius,
            },
            Self::Box {
                center: (x, y),
                size: (width, height),
            } => Self::Box {
                center: (x * across, x * slant + y * along),
                size: (width * across.abs(), height * along),
            },
        }
    }
    /// Collider2D.OverlapPoint.
    pub(crate) fn contains(&self, at: Vec2) -> bool {
        match *self {
            Self::Circle { center, radius } => within(center, at, radius),
            Self::Box { center, size } => {
                (center.0 - at.0).abs() <= size.0 / 2. && (center.1 - at.1).abs() <= size.1 / 2.
            }
        }
    }
}

/// `(x, y)` as one that faces `direction` sees it, which lies up of a unit that faces up.
pub(crate) fn turned_up((x, y): Vec2, direction: u8) -> Vec2 {
    match direction {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        3 => (y, -x),
        _ => unreachable!(),
    }
}

/// A row of range_table.json, as it lies for a unit that faces up.
#[derive(Clone, Debug, Default)]
pub(crate) struct RangeRow {
    /// 2AACE94 appends grids in serialized order; only box construction sorts a scratch list (44395C8).
    pub tiles: Vec<GridPosition>,
    /// ConstructBoundingBoxes 44392F0 of the tiles.
    pub boxes: Arc<[Shape]>,
}

impl RangeRow {
    pub fn new(tiles: Vec<GridPosition>) -> Self {
        let has = |row, col| tiles.contains(&GridPosition { row, col });
        let mut left = tiles.clone();
        left.sort_by_key(|tile| (tile.row, tile.col));
        let mut boxes = Vec::new();
        // _TryFindBoundingBox 4439984: each tile that no box has yet grows to the right and then up, over
        // those of others too.
        while let Some(&GridPosition { row, col }) = left.first() {
            let right = (col..).take_while(|&col| has(row, col)).last();
            let right = right.expect("it has the first");
            let full = |&row: &i32| (col..=right).all(|col| has(row, col));
            let top = (row..).take_while(full).last();
            let top = top.expect("it has the first");
            left.retain(|t| !((row..=top).contains(&t.row) && (col..=right).contains(&t.col)));
            let middle = |from: i32, to: i32| (from + to) as f32 / 2.;
            boxes.push(Shape::Box {
                center: (middle(col, right), middle(row, top)),
                size: ((right - col + 1) as f32, (top - row + 1) as f32),
            });
        }
        Self {
            tiles,
            boxes: boxes.into(),
        }
    }
}

/// range_table.json, by `rangeId`.
pub(crate) type RangeTable = BTreeMap<String, RangeRow>;

/// What an ability asks of a range (Range.Options).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RangeOptions {
    pub id: Option<Arc<str>>,
    /// Below zero for that of the collider itself.
    pub radius: f32,
}

/// A range as the prefab has it.
#[derive(Clone, Debug)]
pub(crate) struct RangeData {
    pub path: PartPath,
    pub class: Arc<dyn RangeClass>,
    /// Whether it lies below what turns with its unit.
    pub turns: bool,
    /// Per facing, relative to the facing axes. None for the identity transform.
    pub frames: Option<Arc<[(Frame, f32); 4]>>,
    /// `_useBlackboardRangeId`.
    pub reads_board: bool,
    /// The layer of its colliders if they are no triggers. A pushed enemy runs into those of an aura.
    pub solid: Option<i32>,
}

/// A range in a battle.
#[derive(Clone, Debug)]
pub(crate) struct Range {
    data: RangeData,
    pub projectile: Option<InstanceId>,
    pub owner: ObjectPtr,
    /// The colliders as they were made (m_originColliders). `None` before that.
    pub origin: Option<Vec<Shape>>,
    /// m_allColliders.
    pub shapes: Vec<Shape>,
    /// Retired extern boxes are still physical, but no longer part of range queries.
    pending: Vec<Shape>,
    /// m_loadedRangeId.
    pub loaded: Option<Arc<str>>,
    pub grids: Arc<[GridPosition]>,
    pub listening: bool,
    pub grid_board: Option<Arc<Blackboard>>,
    /// m_currentExtend.
    extend: Fp,
}

impl Range {
    pub(crate) fn path(&self) -> PartPath {
        self.data.path
    }
    fn frame(&self, direction: u8) -> (Frame, f32) {
        self.data
            .frames
            .as_ref()
            .map_or((Frame::BODY, 0.), |f| f[direction as usize])
    }
    fn query_frame(&self, direction: u8) -> Frame {
        Frame {
            origin: (0., 0.),
            ..self.frame(direction).0
        }
    }
    // 3149884: even an unchanged box is replaced, not edited in place.
    fn mark_pending(&mut self) {
        let origin = self.origin.get_or_insert_with(|| self.shapes.clone());
        self.pending
            .extend(self.shapes.iter().skip(origin.len()).copied());
        self.shapes.clone_from(origin);
    }
    pub(in crate::engine::battle) fn include_pending(
        &self,
        shapes: &mut Vec<Shape>,
        direction: u8,
    ) {
        if self.pending.is_empty() {
            return;
        }
        let start = self.origin.as_ref().unwrap().len();
        let frame = self.projection(direction);
        // Preserve the fixture indices of earlier batches until DestroyPending.
        shapes.splice(
            start..start,
            self.pending.iter().map(|shape| shape.in_frame(frame)),
        );
    }
    fn projection(&self, direction: u8) -> Frame {
        if self.projectile.is_some() {
            self.frame(direction).0
        } else {
            self.query_frame(direction)
        }
    }
    pub(crate) fn projected(&self, direction: u8) -> impl Iterator<Item = Shape> {
        let frame = self.projection(direction);
        self.shapes.iter().map(move |s| s.in_frame(frame))
    }
    pub(in crate::engine::battle) fn mounted(&self, direction: u8) -> impl Iterator<Item = Shape> {
        let frame = self.frame(direction).0;
        self.shapes.iter().map(move |s| s.in_frame(frame))
    }
    pub(crate) fn tiles(&self, battle: &BattleController, at: Vec2) -> Vec<GridPosition> {
        let direction = battle.range_direction(self);
        battle
            .all_tiles()
            .filter(|tile| {
                let (x, y) = tile.center();
                let point = turned_up((x - at.0, y - at.1), direction);
                self.projected(direction).any(|shape| shape.contains(point))
            })
            .collect()
    }
    /// [`RangeData::solid`].
    pub(crate) fn solid(&self) -> Option<i32> {
        self.data.solid
    }
}

/// Whom a query takes: first the conditions, then the check of the selector that asks.
pub(crate) struct Ask<'a> {
    pub options: &'a TargetOptions,
    pub by: Option<&'a SelectorRef>,
}

impl Ask<'_> {
    pub fn takes(&self, battle: &mut BattleController, id: InstanceId) -> bool {
        self.options.verify(battle, id) && self.by.is_none_or(|by| battle.validates(by, id))
    }
}

/// The class of a range. `crate::parts::target::range` has them.
pub(crate) trait RangeClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// OnInit (slot 15): it makes the colliders, of which some are not made twice.
    fn init(&self, _: &mut Range, _: &RangeOptions, _: &RangeTable) {}
    fn set_board(&self, _: &mut Range, _: &Blackboard) {}
    fn initialized(&self, _: &mut BattleController, _: &RangeRef, _: InstanceId) {}
    fn update_options(&self, b: &mut BattleController, r: &RangeRef, options: &RangeOptions) {
        let run = Arc::clone(&b.running_game().run);
        self.init(b.ranges.get_mut(r), options, &run.ranges);
        b.sync_range_places(r);
    }
    fn add_pattern(
        &self,
        _: &mut BattleController,
        _: &RangeRef,
        _: GridPosition,
        _: &str,
    ) -> bool {
        false
    }
    fn use_origin(&self) -> bool {
        true
    }
    fn contains_target(&self, b: &BattleController, r: &RangeRef, target: InstanceId) -> bool {
        let [x, y, _] = b.root_position(target);
        b.range_holds(r, (x, y))
    }
    fn refresh(&self, _: &mut BattleController, _: &RangeRef, _: InstanceId, _: Fp) {}
    /// The colliders with this extension, if it takes one (`extendable`, UpdateExtend slot 16).
    fn extended(&self, _: &[Shape], _: Fp) -> Option<Vec<Shape>> {
        None
    }
    /// DoFindTargets_DISPOSE (slot 11) around `at`, here as a PhysicsRange has it (2AB03EC). `None` is null,
    /// which is not an empty list.
    fn find_targets(
        &self,
        battle: &mut BattleController,
        range: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        Some(battle.overlap(range, at, ask))
    }
    /// CheckTargetIn (slot 13) of a point, here as a PhysicsRange has it (2AB07B4).
    fn holds(&self, battle: &BattleController, range: &Range, from: Vec2, at: Vec2) -> bool {
        let direction = battle.range_direction(range);
        let point = turned_up((at.0 - from.0, at.1 - from.1), direction);
        range
            .projected(direction)
            .inspect(|shape| battle.sync_bounds(range, shape))
            .any(|shape| shape.contains(point))
    }
    /// FindTiles (slot 12) around `at`, in rows from the bottom: those whose centre is in a collider (2A9ACC0).
    fn find_tiles(&self, battle: &BattleController, range: &Range, at: Vec2) -> Vec<GridPosition> {
        if !range.shapes.is_empty() {
            battle.sync_search(range, at); // 2AB0740, 2A9AFD8
        }
        range.tiles(battle, at)
    }
}

/// The two views share insertion and removal order (29CC968, 29CD16C).
#[derive(Clone, PartialEq)]
pub(crate) struct AttackTiles {
    pub id: InstanceId,
    pub current: Arc<[GridPosition]>,
    pub origin: Arc<[GridPosition]>,
}
impl BattleController {
    pub(in crate::engine::battle) fn init_attack_ranges(&mut self) {
        use crate::engine::{Arg, BattleEvent::*, Listener};
        for event in [UnitBorn, UnitFinish, RallypointReborn, RangeChanged] {
            let callback: Listener = Arc::new(move |b, (unit, _)| {
                let Some(id) = unit.filter(|&x| b.is_character(x)) else {
                    return;
                };
                let index = b.attack_ranges().iter().position(|row| row.id == id);
                if event == UnitFinish {
                    let Some(i) = index else {
                        return;
                    };
                    b.running_game().attack_ranges.remove(i);
                } else {
                    if !b.unit(id).inited || b.unit(id).dummy {
                        return;
                    }
                    let row = AttackTiles {
                        id,
                        current: b.attack_range_tiles(id, false),
                        origin: b.attack_range_tiles(id, true),
                    };
                    let rows = &mut b.running_game().attack_ranges;
                    if let Some(i) = index {
                        if event == RangeChanged && rows[i] == row {
                            return;
                        }
                        rows[i] = row;
                    } else {
                        rows.push(row);
                    }
                }
                b.emit(AttackTilesUpdated, id, Arg::Nothing);
            });
            self.events.listen(event, false, &callback);
        }
    }
    pub(crate) fn attack_ranges(&self) -> &[AttackTiles] {
        &self.game().unwrap().attack_ranges
    }
    /// ExternColliderBatch overlays leave the original shapes intact for CheckTargetInOriginRange.
    pub(crate) fn replace_range_tiles(
        &mut self,
        r: &RangeRef,
        id: InstanceId,
        tiles: Vec<GridPosition>,
    ) {
        let at = self.grid(id);
        let direction = self.range_direction(self.ranges.get(r));
        let offsets = tiles
            .into_iter()
            .map(|tile| {
                let (x, y) = turned_up(
                    ((tile.col - at.col) as f32, (tile.row - at.row) as f32),
                    direction,
                );
                GridPosition {
                    row: y as i32,
                    col: x as i32,
                }
            })
            .collect();
        let range = self.ranges.get_mut(r);
        range.mark_pending();
        range
            .shapes
            .extend_from_slice(&RangeRow::new(offsets).boxes);
        self.install_boxes(r);
        self.range_changed(id);
        self.retire_after_physics(r, id);
    }
    /// _CollectColliders 3149A24: AddComponent on a live object, so the boxes take their numbers now and not with
    /// the next step.
    fn install_boxes(&mut self, r: &RangeRef) {
        let range = self.ranges.get(r);
        let loaded = range.origin.as_ref().unwrap().len();
        let first = loaded + range.pending.len();
        let slots = first..first + range.shapes.len() - loaded;
        for watch in self.contacts.iter().filter(|w| w.range() == Some(r)) {
            let (active, serial) = match &watch.owner {
                Toucher::Aura(a, _) => {
                    let owner = self.ability(a).owner.lock(self);
                    let active = owner.is_some_and(|id| self.unit_object_active(id));
                    (active, watch.index)
                }
                Toucher::Part(me) => (true, self.instance_uid(me.projectile)),
            };
            if active {
                let slots = slots.clone();
                self.places.install_boxes(&watch.owner, serial, slots);
            }
        }
    }
    /// 314D53C, 2EB9D48 → 314A270: one yield, not a whole frame from now.
    pub(crate) fn retire_after_physics(&mut self, r: &RangeRef, id: InstanceId) {
        let host = self.is_projectile(id).then(|| self.shot(id).host);
        let owner = ObjectPtr::new(self, id);
        let r = r.clone();
        self.invoke_next_fixed_frame(host, move |b| {
            if owner.lock(b).is_some() {
                b.destroy_pending(&r, false);
            }
        });
    }
    pub(crate) fn destroy_pending(&mut self, r: &RangeRef, clear: bool) {
        let range = self.ranges.get_mut(r);
        if clear {
            range.mark_pending();
        }
        let n = range.pending.len();
        if n == 0 {
            return;
        }
        range.pending.clear();
        let first = range.origin.as_ref().unwrap().len();
        for watch in self.contacts.iter().filter(|w| w.range() == Some(r)) {
            self.places.retire_boxes(&watch.owner, first, n);
        }
        self.dispatch_contacts();
    }
    pub(crate) fn range_changed(&mut self, id: InstanceId) {
        self.unit_mut(id).attack_tiles = [None, None];
        self.emit(
            crate::engine::BattleEvent::RangeChanged,
            id,
            crate::engine::Arg::Nothing,
        );
    }
    pub(in crate::engine::battle) fn make_range(
        &mut self,
        data: RangeData,
        owner: ObjectPtr,
    ) -> RangeRef {
        self.ranges.insert(Range {
            data,
            projectile: None,
            owner,
            origin: None,
            grids: Arc::default(),
            listening: false,
            grid_board: None,
            shapes: Vec::new(),
            pending: Vec::new(),
            loaded: None,
            extend: Fp::from(0),
        })
    }

    /// One of a projectile, which is no unit's and which nothing turns or extends.
    pub(crate) fn make_free_range(&mut self, data: RangeData) -> RangeRef {
        self.make_range(data, ObjectPtr::NULL)
    }
    pub(crate) fn set_shot_tiles(
        &mut self,
        r: &RangeRef,
        at: GridPosition,
        tiles: &[GridPosition],
        direction: u8,
    ) {
        let offsets = tiles
            .iter()
            .map(|g| {
                let (x, y) = turned_up(
                    ((g.col - at.col) as f32, (g.row - at.row) as f32),
                    direction,
                );
                GridPosition {
                    row: y as i32,
                    col: x as i32,
                }
            })
            .collect();
        let range = self.ranges.get_mut(r);
        range.mark_pending();
        // Group boxes in source coordinates, then turn the batch back to map axes.
        for &shape in RangeRow::new(offsets).boxes.iter() {
            if let Shape::Box { center, size } = shape {
                range.shapes.push(Shape::Box {
                    center: turned_up(center, (4 - direction) % 4),
                    size: if direction % 2 != 0 {
                        (size.1, size.0)
                    } else {
                        size
                    },
                });
            }
        }
        self.install_boxes(r);
    }
    pub(crate) fn range_shapes(&self, range: &RangeRef) -> Vec<Shape> {
        self.ranges.get(range).mounted(0).collect()
    }

    fn sync_range_places(&mut self, range: &RangeRef) {
        let r = self.ranges.get(range);
        if let Some(id) = r.projectile.or_else(|| r.owner.lock(self)) {
            self.places
                .load(id, r.path(), r.loaded.as_ref(), r.shapes.len());
            self.places.reshape(id, r, self.range_direction(r));
            self.dispatch_contacts();
        }
    }

    /// Range.Reset 2AB32FC, with what its unit extends it by now.
    pub(crate) fn reset_range(
        &mut self,
        range: &RangeRef,
        options: &RangeOptions,
        board: &Blackboard,
    ) {
        let run = Arc::clone(&self.running_game().run);
        let own = self.ranges.get_mut(range);
        let mut options = options.clone();
        if let Some(id) = board.text("range_id").filter(|_| own.data.reads_board) {
            options.id = Some(id.into());
        }
        let class = Arc::clone(&own.data.class);
        class.init(own, &options, &run.ranges);
        self.sync_range_places(range);
        let own = self.ranges.get_mut(range);
        let listen = own.grid_board.is_none();
        class.set_board(own, board);
        let listen = listen && own.grid_board.is_some();
        own.extend = Fp::from(0);
        if let Some(owner) = own.owner.lock(self) {
            class.initialized(self, range, owner);
            if listen && !self.unit(owner).dummy {
                use crate::engine::{BattleEvent, Listener, UnitEvent};
                let events = [
                    BattleEvent::UnitBorn,
                    BattleEvent::UnitFinish,
                    BattleEvent::UnitReborn,
                    // 2A9612C: OnEnable adds this one.
                    BattleEvent::CharacterDirectionChanged,
                ];
                let r = range.clone();
                // 2A97344: a character on the path, a dummy never.
                let update: Listener = Arc::new(move |b, (who, _)| {
                    let own = b.ranges.get(&r);
                    let on_path = who
                        .filter(|&id| b.is_character(id) && !b.unit(id).dummy)
                        .and_then(|id| b.root_tile(id))
                        .is_some_and(|tile| own.grids.contains(&tile));
                    let extend = own.extend;
                    if on_path {
                        class.refresh(b, &r, owner, extend);
                        b.range_changed(owner);
                    }
                });
                for event in events {
                    self.events.listen(event, false, &update);
                }
                let r = range.clone();
                let finish: Listener = Arc::new(move |b, _| {
                    for event in events {
                        b.events.forget(event, &update);
                    }
                    b.ranges.get_mut(&r).grid_board = None;
                });
                self.unit_mut(owner)
                    .events
                    .listen(UnitEvent::Finish, true, &finish);
            }
            self.unit_mut(owner).attack_tiles = [None, None];
            let extend = self.unit(owner).get(Attribute::RangeForwardExtend);
            self.extend_range(range, extend, true);
        }
    }

    /// UpdateExtend (slot 16). One that takes no extension stays as it is, and so does one that has it already
    /// unless by `force`.
    pub(crate) fn extend_range(&mut self, range: &RangeRef, extend: Fp, force: bool) {
        let own = self.ranges.get_mut(range);
        if !force && extend == own.extend {
            return;
        }
        if own.grid_board.is_some() {
            own.extend = extend;
            let class = own.data.class.clone();
            if let Some(id) = own.owner.lock(self) {
                class.refresh(self, range, id, extend);
            }
            return;
        }
        let shapes = own.origin.as_deref();
        if let Some(shapes) = shapes.and_then(|shapes| own.data.class.extended(shapes, extend)) {
            (own.shapes, own.extend) = (shapes, extend);
            let (shot, unit) = (own.projectile, own.owner);
            let unit = unit.lock(self).filter(|_| shot.is_none());
            if let Some(id) = shot.or(unit) {
                let r = self.ranges.get(range);
                self.places.reshape(id, r, self.range_direction(r));
            }
            if let Some(id) = unit {
                self.unit_mut(id).attack_tiles = [None, None];
            }
        }
    }

    pub(crate) fn range_mut(&mut self, r: &RangeRef) -> &mut Range {
        self.ranges.get_mut(r)
    }
    pub(crate) fn add_range_pattern(&mut self, r: &RangeRef, at: GridPosition, key: &str) -> bool {
        self.grid_range(r)
            .data
            .class
            .clone()
            .add_pattern(self, r, at, key)
    }
    pub(crate) fn update_range_options(&mut self, r: &RangeRef, options: &RangeOptions) {
        self.grid_range(r)
            .data
            .class
            .clone()
            .update_options(self, r, options);
    }
    pub(crate) fn grid_range(&self, r: &RangeRef) -> &Range {
        self.ranges.get(r)
    }
    pub(crate) fn update_grids(&mut self, r: &RangeRef, id: InstanceId, grids: Vec<GridPosition>) {
        let range = self.ranges.get_mut(r);
        if *range.grids != grids {
            range.grids = grids.into();
            self.unit_mut(id).attack_tiles = [None, None];
        }
    }
    /// 2989D78 → 2AB36D0: a tile passes the same options but no selector.
    pub(crate) fn find_in_range(
        &mut self,
        range: &RangeRef,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let own = self.ranges.get(range).clone();
        own.data.class.find_targets(self, &own, at, ask)
    }

    pub(crate) fn mode_selector(&self, id: InstanceId) -> Option<SelectorRef> {
        let unit = self.unit(id);
        let trigger = unit.modes.get(unit.mode)?.trigger.as_ref()?;
        self.trigger(trigger).selector.clone()
    }
    /// 2BC7110 / 2BC7500. A display selector overrides the trigger, not its extra ranges.
    pub(crate) fn attack_range_tiles(
        &mut self,
        id: InstanceId,
        origin: bool,
    ) -> Arc<[GridPosition]> {
        let u = self.unit(id);
        let index = usize::from(origin);
        if let Some(cached) = &u.attack_tiles[index] {
            return cached.clone();
        }
        let spec = u.combat.modes.get(u.mode);
        let display = spec
            .and_then(|m| m.display)
            .map(|key| u.selectors[key.0].clone())
            .or_else(|| self.mode_selector(id));
        let extras = spec
            .into_iter()
            .flat_map(|m| &m.extra_display)
            .map(|key| u.selectors[key.0].clone());
        let mut tiles = Vec::new();
        for selector in display.into_iter().chain(extras) {
            tiles.extend(
                self.all_tiles()
                    .filter(|tile| {
                        self.selector_contains(&selector, tile.center(), origin)
                            && !tiles.contains(tile)
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let tiles: Arc<[_]> = tiles.into();
        self.unit_mut(id).attack_tiles[index] = Some(tiles.clone());
        tiles
    }

    pub(crate) fn find_tiles_in_range(&self, range: &RangeRef, at: Vec2) -> Vec<GridPosition> {
        let own = self.ranges.get(range);
        own.data.class.find_tiles(self, own, at)
    }

    /// CheckTargetIn (slot 13) of something that is only a point.
    /// CheckTargetInOriginRange (2AB0C6C) retains the original shapes across extensions.
    pub(crate) fn point_in_range(&self, range: &RangeRef, at: Vec2, origin: bool) -> bool {
        let own = self.ranges.get(range);
        let Some(owner) = own.owner.lock(self) else {
            return false;
        };
        let [x, y, _] = self.range_position(owner, own);
        let from = (x, y);
        if let (true, Some(shapes)) = (origin && own.data.class.use_origin(), &own.origin) {
            let direction = self.range_direction(own);
            let point = turned_up((at.0 - x, at.1 - y), direction);
            let frame = own.query_frame(direction);
            return shapes
                .iter()
                .inspect(|shape| self.sync_bounds(own, shape))
                .any(|shape| shape.in_frame(frame).contains(point));
        }
        own.data.class.holds(self, own, from, at)
    }
    pub(crate) fn range_holds_target(&self, r: &RangeRef, id: InstanceId) -> bool {
        self.grid_range(r).data.class.contains_target(self, r, id)
    }
    pub(crate) fn range_holds(&self, range: &RangeRef, at: Vec2) -> bool {
        self.point_in_range(range, at, false)
    }

    /// Every tile of the map, in rows from the bottom.
    pub(crate) fn all_tiles(&self) -> impl Iterator<Item = GridPosition> + use<> {
        let map = &self.game().expect("units exist only in a game").stage().map;
        let (width, height) = (map.width as i32, map.height as i32);
        (0..height).flat_map(move |row| (0..width).map(move |col| GridPosition { row, col }))
    }

    /// Whether the body of `target` overlaps a collider of the range, whose unit it is around.
    #[cfg(test)]
    pub(crate) fn range_touches(&self, range: &RangeRef, target: InstanceId) -> bool {
        let own = self.ranges.get(range);
        let Some(owner) = own.owner.lock(self) else {
            return false;
        };
        let [x, y, _] = self.range_position(owner, own);
        let direction = self.range_direction(own);
        own.projected(direction)
            .any(|shape| self.touches(&shape, (x, y), direction, target))
    }

    /// SafeBounds (2AB09A8) and contacts see the resting object; DoFindTargets moves it (2AB0548).
    pub(in crate::engine::battle) fn range_position(
        &self,
        id: InstanceId,
        range: &Range,
    ) -> [f32; 3] {
        let mut at = self.root_position(id);
        if self.is_enemy(id) {
            at = self
                .places
                .range_root(id, range.path(), self.unit(id).direction, at);
        }
        let [x, y, z] = at;
        let d = self.range_direction(range);
        let (frame, dz) = range.frame(d);
        let (dx, dy) = turned_up(frame.origin, (4 - d) % 4);
        [x + dx, y + dy, z + dz]
    }

    /// The direction that turns the colliders of a range, which face up without it.
    pub(crate) fn range_direction(&self, range: &Range) -> u8 {
        let owner = range.owner.lock(self).filter(|_| range.data.turns);
        owner.map_or(0, |owner| self.unit(owner).direction)
    }

    /// Whether the body of `target` overlaps the collider around `at`.
    fn touches(&self, shape: &Shape, at: Vec2, direction: u8, target: InstanceId) -> bool {
        let facing = turned_up((1., 0.), (4 - direction) % 4);
        self.touches_root(shape, at, facing, target)
    }

    /// OverlapArea and OverlapCircle (2A9AC08/C78) both test the actual, unturned root fixture.
    pub(in crate::engine::battle) fn touches_root(
        &self,
        shape: &Shape,
        at: Vec2,
        (c, s): Vec2,
        target: InstanceId,
    ) -> bool {
        let Some((_, root)) = self.places.root_collider(target) else {
            return false;
        };
        let [x, y, _] = self.root_position(target);
        let (x, y) = (x - at.0, y - at.1);
        match root {
            Shape::Circle {
                center: (a, b),
                radius,
            } => {
                let (x, y) = (x + a, y + b);
                shape.touches((x * c + y * s, y * c - x * s), radius)
            }
            Shape::Box {
                center: (a, b),
                size: (w, h),
            } => shape.meets_box((c, s), (x + a, y + b), (w * 0.5, h * 0.5)),
        }
    }

    /// Box2dPhysicsUtil.FindTargets_DISPOSE 2A99E38 of the colliders of a range.
    pub(crate) fn overlap(&mut self, own: &Range, at: Vec2, ask: &Ask<'_>) -> Vec<InstanceId> {
        self.sync_search(own, at);
        let direction = self.range_direction(own);
        let shapes = self.searched(own);
        self.overlap_by(shapes.into_iter(), ask, |battle, shape, id| {
            battle.touches(shape, at, direction, id)
        })
    }
    /// The shapes that a query of the range asks with.
    pub(in crate::engine::battle) fn searched(&self, own: &Range) -> Vec<Shape> {
        let mut shapes = self.asked(own, self.range_direction(own));
        if let Some(id) = own.projectile.filter(|_| own.data.turns) {
            for shape in &mut shapes {
                *shape = self.shot_bounds(id, *shape);
            }
        }
        shapes
    }
    /// The same of any colliders, by who touches one and who is taken.
    pub(crate) fn overlap_by(
        &mut self,
        shapes: impl Iterator<Item = Shape>,
        ask: &Ask<'_>,
        touches: impl Fn(&Self, &Shape, InstanceId) -> bool,
    ) -> Vec<InstanceId> {
        let mut found = Vec::new();
        'shapes: for shape in shapes {
            // 2A99F94 filters by layer before the cap; 2A9A578–594 does not recheck side.
            let touched = self.active_unit_bodies().filter(|&id| {
                self.unit(id).in_layer_mask(ask.options.side_mask) && touches(self, &shape, id)
            });
            let mut touched: Vec<_> = touched.collect();
            // Whoever does not pass has taken a place too. Which ones Unity leaves out beyond the last is not
            // recorded: here it is those with the highest UID.
            touched.sort_by_key(|&id| self.instance_uid(id));
            touched.truncate(MOST);
            for id in touched {
                // 2A9A504–53C: validity and life are checked after overlap, not before the cap.
                if self.instance_uid(id) != 0
                    && self.alive(id)
                    && !found.contains(&id)
                    && ask.options.verify_any_side(self, id)
                    && ask.by.is_none_or(|by| self.validates(by, id))
                {
                    found.push(id);
                    if found.len() == MOST {
                        break 'shapes;
                    }
                }
            }
        }
        found.sort_by_key(|&id| self.instance_uid(id));
        found
    }

    /// LitePhysicsUtil.FindTargetsInBox_DISPOSE 2AAB6E4: whose tile is one of those of the range `id` around
    /// `at`, by side and then in the order of their tables. It asks neither whether they are alive nor for a
    /// limit, and an unknown range has no one. A giant boss is on its other tiles too (CheckContainsPosition
    /// 2AABC50).
    pub(crate) fn find_on_tiles(
        &self,
        id: &str,
        at: GridPosition,
        direction: u8,
        options: &TargetOptions,
    ) -> Vec<InstanceId> {
        let run = &self.game().expect("units exist only in a game").run;
        let Some(range) = run.ranges.get(id) else {
            return Vec::new();
        };
        let holds = |to: GridPosition| {
            let to = ((to.col - at.col) as f32, (to.row - at.row) as f32);
            let (col, row) = turned_up(to, direction);
            let (row, col) = (row as i32, col as i32);
            range.tiles.contains(&GridPosition { row, col })
        };
        let within = |&id: &InstanceId| {
            let giant = self.is_enemy(id) && self.is_giant_boss(id);
            let more = giant.then(|| self.enemy(id).sub_tiles.iter());
            let on = holds(self.grid(id)) || more.into_iter().flatten().any(|&tile| holds(tile));
            on && options.verify(self, id)
        };
        let units = options.sides().flat_map(|side| self.tables().of_side(side));
        units.copied().filter(within).collect()
    }

    /// Who stands within `radius` of `at`, by side and then in the order of their tables (2AABE30), or in the
    /// order of the dynamic `tree` (2AA5510). It asks for no more than [`Self::find_on_tiles`].
    pub(crate) fn find_in_circle(
        &self,
        [x, y, _]: [f32; 3],
        radius: f32,
        tree: bool,
        options: &TargetOptions,
    ) -> Vec<InstanceId> {
        let radius = radius.max(0.);
        let within = |&id: &InstanceId| {
            let [a, b, _] = self.root_position(id);
            let square = (a - x) * (a - x) + (b - y) * (b - y);
            square.sqrt() - radius <= EPS && options.verify(self, id)
        };
        if tree {
            let mut found = self.query_circle((x, y), radius, false);
            found.retain(within);
            return found;
        }
        let units = options.sides().flat_map(|side| self.tables().of_side(side));
        units.copied().filter(within).collect()
    }
}

#[test]
fn overlap_uses_a_strict_gap_after_the_radii() {
    let wall = Shape::Box {
        center: (0., 4.),
        size: (1., 1.),
    };
    assert!(wall.touches((0., f32::from_bits(0x4093_851f)), 0.1));
    assert!(!wall.touches((0., f32::from_bits(0x4093_8522)), 0.1));
    let circle = Shape::Circle {
        center: (0., 0.),
        radius: 0.5,
    };
    assert!(circle.touches((1. + 9. * f32::EPSILON, 0.), 0.5));
    assert!(!circle.touches((1. + 10. * f32::EPSILON, 0.), 0.5));
}

#[test]
fn the_tiles_of_a_range_make_boxes_that_can_overlap() {
    let tile = |(col, row)| GridPosition { row, col };
    let boxes = |tiles: &[(i32, i32)]| {
        let row = RangeRow::new(tiles.iter().copied().map(tile).collect());
        row.boxes.to_vec()
    };
    let rect = |center, size| Shape::Box { center, size };
    // A column, and a cross: the bar first grows from its left end, the rest of the column from its foot.
    assert_eq!(boxes(&[(0, 0), (0, 1), (0, 2)]), [rect((0., 1.), (1., 3.))]);
    let cross = [(0, 0), (-1, 1), (0, 1), (1, 1), (0, 2)];
    let own = [rect((0., 1.), (1., 3.)), rect((0., 1.), (3., 1.))];
    assert_eq!(boxes(&cross), own);
}
