//! The points of a route. [`CHECKPOINTS`] names each class by its CheckpointType: another one is an
//! implementation here and a line there.
use crate::engine::{BattleController, Fp};
use crate::entity::cursor::{At, Cursor};
use crate::math::{Vec2, norm, within};
use crate::stage::map::TileMap;
use crate::stage::route::{CheckpointData, seconds};
use crate::stage::{GridPosition, RouteMap, Stage};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};

const REACH: f32 = f32::from_bits(0x3d4c_cccd);

/// BasicCursor.Checkpoint, with what its classes keep.
#[derive(Clone, Debug)]
pub(crate) struct Point {
    pub(crate) class: &'static dyn CheckpointClass,
    pub(crate) data: CheckpointData,
    /// m_offset of a MoveCheckpoint.
    offset: Vec2,
    /// m_time.
    time: Fp,
    /// m_loopCursor and m_inDeadLoop of a PatrolMoveCheckpoint.
    loops: i32,
    locked: bool,
}

impl Point {
    pub(crate) fn new(data: CheckpointData) -> Self {
        let class = class(data.kind);
        Self {
            class: class.expect("loading finds the class of each point"),
            data,
            offset: (0., 0.),
            time: Fp::from(0),
            loops: 0,
            locked: false,
        }
    }
}

/// Where a point is asked from.
pub(crate) struct Here<'a> {
    pub(crate) stage: &'a Stage,
    pub(crate) cursor: &'a Cursor,
    /// The number of the point.
    pub(crate) index: usize,
    /// GetLocatorPosition of the cursor.
    pub(crate) locator: Vec2,
    /// BattleController.fixedPlayTime.
    pub(crate) now: Fp,
    pub(crate) player_time: Fp,
    pub(crate) boss_wave: Option<i32>,
}

impl Here<'_> {
    fn point(&self) -> &Point {
        &self.cursor.points[self.index]
    }
    fn node(&self, grid: GridPosition) -> Option<crate::stage::route::Node> {
        let map = RouteMap::Checkpoint(self.index);
        self.cursor.node(self.stage, map, grid)
    }
}

pub(crate) trait CheckpointClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// Whether it is a MoveCheckpoint, and whether it is a PosRelatedCheckpoint.
    fn moves(&self) -> bool {
        false
    }
    fn placed(&self) -> bool {
        self.moves()
    }
    fn disappears(&self) -> bool {
        false
    }
    /// Whether a cursor that ignores all but the points to move to stops at it (2977490).
    fn stays(&self) -> bool {
        self.placed()
    }
    /// needUpdateLocationAfterReached.
    fn relocates(&self) -> bool {
        false
    }
    fn begin(&self, _: &mut BattleController, _: At, _index: usize) {}
    fn tick(&self, _: &mut Point, _: bool, _dt: Fp) {}
    /// targetPos.
    fn target(&self, point: &Point) -> Vec2 {
        point.data.position.center()
    }
    fn reached(&self, here: &Here<'_>) -> bool;
    fn direction(&self, _: &Here<'_>) -> Vec2 {
        (0., 0.)
    }
    /// GetNextGrid.
    fn next_grid(&self, _: &Here<'_>, grid: GridPosition) -> GridPosition {
        grid
    }
    /// NextCursor.
    fn next(&self, _: &mut [Point], index: usize) -> usize {
        index + 1
    }
}

use super::registry::CHECKPOINTS;

pub(crate) fn class(kind: i32) -> Option<&'static dyn CheckpointClass> {
    let own = CHECKPOINTS.iter().find(|(known, _)| *known == kind);
    own.map(|(_, class)| *class)
}

/// MoveCheckpoint (2977824).
#[derive(Debug)]
pub(super) struct Move;

/// GetNextDirection 2977DB8: `end` is added to the place of the last node.
fn heads(here: &Here<'_>, end: Vec2) -> Vec2 {
    let (x, y) = here.locator;
    let grid = GridPosition::from_vector_position(x, y);
    let Some(node) = here.node(grid).filter(|node| node.valid()) else {
        return (0., 0.);
    };
    let next = node.next_grid(grid);
    let (mut u, mut v) = next.center();
    if next == here.point().data.position {
        (u, v) = (u + end.0, v + end.1);
    }
    norm((u - x, v - y))
}

/// OnBegin 2978698, 29798E8.
fn offset(battle: &mut BattleController, at: At, index: usize, fixed: Vec2) {
    let data = battle.cursor(at).points[index].data;
    let offset = if data.random_offset {
        battle.map_random().vector2(data.reach_offset)
    } else {
        fixed
    };
    battle.cursor_mut(at).points[index].offset = offset;
}

impl CheckpointClass for Move {
    fn moves(&self) -> bool {
        true
    }
    fn begin(&self, battle: &mut BattleController, at: At, index: usize) {
        let fixed = battle.cursor(at).points[index].data.reach_offset;
        offset(battle, at, index, fixed);
    }
    fn target(&self, point: &Point) -> Vec2 {
        let (x, y) = point.data.position.center();
        (x + point.offset.0, y + point.offset.1)
    }
    /// 297808C: whoever stands where no way leads there has reached it, unless the cursor always checks.
    fn reached(&self, here: &Here<'_>) -> bool {
        let (x, y) = here.locator;
        let grid = GridPosition::from_vector_position(x, y);
        let lost = here.node(grid).is_none_or(|node| !node.valid());
        let point = here.point();
        let reach = point.data.reach_distance.max(REACH);
        lost && !here.cursor.always || within(here.locator, point.class.target(point), reach)
    }
    fn direction(&self, here: &Here<'_>) -> Vec2 {
        heads(here, here.point().offset)
    }
    fn next_grid(&self, here: &Here<'_>, grid: GridPosition) -> GridPosition {
        here.node(grid).map_or(grid, |node| node.next_grid(grid))
    }
}

/// PatrolMoveCheckpoint (297787C).
#[derive(Debug)]
pub(super) struct PatrolMove;

impl CheckpointClass for PatrolMove {
    fn moves(&self) -> bool {
        true
    }
    fn begin(&self, battle: &mut BattleController, at: At, index: usize) {
        Move.begin(battle, at, index);
    }
    /// 2978810. `leads` says that there is a way from where the cursor is.
    fn tick(&self, point: &mut Point, leads: bool, _: Fp) {
        point.loops = 0;
        point.locked &= !leads;
    }
    fn target(&self, point: &Point) -> Vec2 {
        Move.target(point)
    }
    fn reached(&self, here: &Here<'_>) -> bool {
        !here.point().locked && Move.reached(here)
    }
    fn direction(&self, here: &Here<'_>) -> Vec2 {
        if here.point().locked {
            return (0., 0.);
        }
        Move.direction(here)
    }
    fn next_grid(&self, here: &Here<'_>, grid: GridPosition) -> GridPosition {
        if here.point().locked {
            return grid;
        }
        Move.next_grid(here, grid)
    }
    /// 2978940: from the last point of a patrol back to its first one. Who asks more than 51 times
    /// between two updates stays.
    fn next(&self, points: &mut [Point], index: usize) -> usize {
        // IsValidPatrolCheckPoint 29787E4.
        let valid = |point: &Point| (1..=10).contains(&point.data.kind);
        let own = &mut points[index];
        if own.locked {
            return index;
        }
        if own.loops >= 51 {
            own.locked = true;
            return index;
        }
        own.loops += 1;
        if points.get(index + 1).is_some_and(valid) {
            return index + 1;
        }
        let before = points[..index].iter().rev();
        match before.take_while(|point| valid(point)).count() {
            0 => index + 1,
            count => index - count,
        }
    }
}

/// MapOffsetMoveCheckpoint (2977A08).
#[derive(Debug)]
pub(super) struct MapOffsetMove;

impl MapOffsetMove {
    fn end(point: &Point) -> Vec2 {
        let ((x, y), (u, v)) = (point.offset, point.data.reach_offset);
        (x + u, y + v)
    }
}

impl CheckpointClass for MapOffsetMove {
    fn moves(&self) -> bool {
        true
    }
    fn begin(&self, battle: &mut BattleController, at: At, index: usize) {
        offset(battle, at, index, (0., 0.));
    }
    /// 297985C.
    fn target(&self, point: &Point) -> Vec2 {
        let ((x, y), (u, v)) = (Move.target(point), point.data.reach_offset);
        (x + u, y + v)
    }
    fn reached(&self, here: &Here<'_>) -> bool {
        Move.reached(here)
    }
    fn direction(&self, here: &Here<'_>) -> Vec2 {
        heads(here, Self::end(here.point()))
    }
    fn next_grid(&self, here: &Here<'_>, grid: GridPosition) -> GridPosition {
        Move.next_grid(here, grid)
    }
}

/// WaitForSecondsCheckpoint (2977868).
#[derive(Debug)]
pub(super) struct WaitForSeconds;

// 297C654 / 2978FF4: zeroing the timer does not begin the next point yet.
pub(super) fn skip_wait(b: &mut BattleController, at: At, skip: bool) -> bool {
    let cursor = b.cursor_mut(at);
    let Some(point) = cursor
        .points
        .get_mut(cursor.index)
        .filter(|p| p.data.kind == 1)
    else {
        return false;
    };
    if skip {
        b.move_next(at);
    } else {
        point.time = Fp::default();
    }
    true
}

impl CheckpointClass for WaitForSeconds {
    fn begin(&self, battle: &mut BattleController, at: At, index: usize) {
        let point = &mut battle.cursor_mut(at).points[index];
        point.time = seconds(&point.data);
    }
    /// 2978EE4.
    fn tick(&self, point: &mut Point, _: bool, dt: Fp) {
        point.time = (point.time - dt).max(Fp::from(0));
    }
    fn reached(&self, here: &Here<'_>) -> bool {
        here.point().time <= Fp::from(0)
    }
}

/// WaitForPlayTimeCheckpoint (297786C).
#[derive(Debug)]
pub(super) struct WaitForPlayTime;

impl CheckpointClass for WaitForPlayTime {
    fn reached(&self, here: &Here<'_>) -> bool {
        here.now >= seconds(&here.point().data)
    }
}

/// Wait for fragment/wave time (2979234/2979104), not the live scheduler's current epoch.
#[derive(Debug)]
pub(super) struct WaitForSchedule {
    pub(super) fragment: bool,
}
impl CheckpointClass for WaitForSchedule {
    fn reached(&self, here: &Here<'_>) -> bool {
        let snapshot = here.cursor.snapshot;
        let start = if self.fragment {
            snapshot.fragment_start
        } else {
            snapshot.wave_start
        };
        here.player_time >= start + seconds(&here.point().data)
    }
}
/// WaitBossrushWaveCheckPoint.OnBegin 29795D4, get_isReached 297952C.
#[derive(Debug)]
pub(super) struct WaitBossWave;
impl CheckpointClass for WaitBossWave {
    fn begin(&self, b: &mut BattleController, at: At, index: usize) {
        let mode = b.mode.clone();
        if !b.is_enemy(at.id) || mode.boss_waves(b).is_none() {
            return;
        }
        b.mark_enemy_killed(b.current_sid(), at.id, false);
        let (current, waves) = mode.boss_waves(b).unwrap();
        let n = b.cursor(at).points[index].data.time as i32;
        let j = current.wrapping_add(n).wrapping_sub(1);
        let (base, target) = if j < current || j as usize >= waves.len() {
            eprintln!("Invalid BossRush wave {j}");
            (
                waves.len() as i32 - n,
                *waves.last().expect("BossRush has waves"),
            )
        } else {
            (current, waves[j as usize])
        };
        b.cursor_mut(at).points[index].loops = base;
        mode.track_boss_recycle(b, at.id, target);
    }
    fn reached(&self, here: &Here<'_>) -> bool {
        here.boss_wave
            .is_some_and(|current| current - here.point().loops >= here.point().data.time as i32)
    }
}

/// DisappearCheckpoint (2977860).
#[derive(Debug)]
pub(super) struct Disappear;

impl CheckpointClass for Disappear {
    fn disappears(&self) -> bool {
        true
    }
    fn stays(&self) -> bool {
        true
    }
    fn begin(&self, battle: &mut BattleController, at: At, _: usize) {
        battle.set_disappeared(at.id, true);
    }
    fn reached(&self, _: &Here<'_>) -> bool {
        true
    }
}

/// AppearAtPosCheckpoint (2977864).
#[derive(Debug)]
pub(super) struct AppearAtPos;

impl CheckpointClass for AppearAtPos {
    fn placed(&self) -> bool {
        true
    }
    fn relocates(&self) -> bool {
        true
    }
    /// 2978C54.
    fn target(&self, point: &Point) -> Vec2 {
        let ((x, y), (u, v)) = (point.data.position.center(), point.data.reach_offset);
        (x + u, y + v)
    }
    /// 2978D34.
    fn begin(&self, battle: &mut BattleController, at: At, index: usize) {
        let point = &battle.cursor(at).points[index];
        let target = self.target(point);
        battle.set_position(at.id, target);
        battle.set_disappeared(at.id, false);
    }
    fn reached(&self, _: &Here<'_>) -> bool {
        true
    }
}

/// AlertCheckpoint (2977878), which only shows a sign.
#[derive(Debug)]
pub(super) struct Alert;

impl CheckpointClass for Alert {
    fn reached(&self, _: &Here<'_>) -> bool {
        true
    }
}

impl Cursor {
    /// Whether the map of the point `index` leads on from `locator`.
    pub(crate) fn leads(&self, stage: &Stage, index: usize, (x, y): Vec2) -> bool {
        let grid = GridPosition::from_vector_position(x, y);
        let map = RouteMap::Checkpoint(index);
        self.node(stage, map, grid).is_some_and(|node| node.valid())
    }
}

/// The cell of `position`, if it is on the map.
pub(crate) fn cell(map: &TileMap, (x, y): Vec2) -> Option<GridPosition> {
    let grid = GridPosition::from_vector_position(x, y);
    map.contains(grid).then_some(grid)
}
