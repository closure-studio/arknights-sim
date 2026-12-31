//! What leads an enemy along a route.
use crate::engine::InstanceId;
use crate::math::Vec2;
use crate::parts::checkpoint::Point;
use crate::parts::cursor::CursorClass;
use crate::stage::route::{Node, RouteData, RouteRef};
use crate::stage::{GridPosition, RouteMap, Stage};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Which cursor of an enemy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// m_cursor.
    Main,
    /// Those of FearController and AttractController.
    Fear,
    Attract,
    /// m_traceTargetCursor.
    Trace,
    /// The one that its class has beside m_cursor.
    Own,
    /// One whose constructor still runs.
    New,
}

/// A cursor of an enemy.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub(crate) id: InstanceId,
    pub(crate) slot: Slot,
}

/// What the constructor of a cursor is asked for beside what its route says.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CursorOptions {
    pub(crate) moves_only: bool,
    pub(crate) always: bool,
}

/// BasicCursor with what DirectionCursor adds. What a class of its own adds is in `class`.
#[derive(Clone, Debug)]
pub(crate) struct Cursor {
    pub(crate) class: Arc<dyn CursorClass>,
    pub(crate) snapshot: crate::engine::scheduler::Snapshot,
    pub(crate) route: RouteRef,
    pub(crate) data: Arc<RouteData>,
    /// m_cursor.
    pub(crate) index: usize,
    pub(crate) points: Vec<Point>,
    /// m_offset, which cancels the jitter of the birth and not its rounded displacement.
    pub(crate) offset: Vec2,
    /// ignoreAllButMoveCp.
    pub(crate) moves_only: bool,
    /// m_alwaysCheckCurrentPoint.
    pub(crate) always: bool,
    pub(crate) next_grid: GridPosition,
    /// m_visitedMap, whose cells are only marked for a route that visits their centres.
    pub(crate) visited: BTreeSet<(i32, i32)>,
    /// visitEveryTileCenter and visitEveryNodeCenter.
    pub(crate) tile_centers: bool,
    pub(crate) node_centers: bool,
    /// m_isMarkReached, m_reachedOffset and alwaysUsing of a TracePositionCursor.
    pub(crate) marked: bool,
    pub(crate) reached_offset: Vec2,
    pub(crate) always_using: bool,
    /// PathCostProfile of its owner.
    pub(crate) profile: u8,
}

impl Cursor {
    /// What a constructor does before the first point begins (`BattleController::start_cursor`).
    pub(crate) fn new(
        stage: &Stage,
        class: Arc<dyn CursorClass>,
        route: RouteRef,
        offset: Vec2,
        options: CursorOptions,
        position: Vec2,
        profile: u8,
    ) -> Self {
        let data = Arc::clone(&stage.routes.get(&route).data);
        let points = data.checkpoints.iter().copied();
        Self {
            class,
            route,
            snapshot: Default::default(),
            points: points.map(Point::new).collect(),
            index: 0,
            offset,
            moves_only: options.moves_only,
            always: options.always,
            next_grid: GridPosition::from_vector_position(position.0, position.1),
            visited: BTreeSet::new(),
            tile_centers: data.every_tile_center,
            node_centers: data.every_node_center,
            marked: false,
            reached_offset: (0., 0.),
            always_using: false,
            profile,
            data,
        }
    }

    pub(crate) fn node(&self, stage: &Stage, map: RouteMap, grid: GridPosition) -> Option<Node> {
        let route = stage.routes.get(&self.route);
        route.node(&stage.map, self.profile, map, grid)
    }

    /// The first point from the current one on that `is` one of those that are asked for, in the order in
    /// which the cursor goes on. Peeking counts for a patrol.
    pub(crate) fn ahead(&mut self, is: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        let mut index = self.index;
        while index < self.points.len() {
            if is(self, index) {
                return Some(index);
            }
            let next = self.peek(index);
            if next == index {
                return None;
            }
            index = next;
        }
        None
    }

    /// IgnoreAllButMoveCp 2977A48: advance without beginning the checkpoint.
    pub(crate) fn set_moves_only(&mut self, value: bool) {
        self.moves_only = value;
        while value
            && self
                .points
                .get(self.index)
                .is_some_and(|p| !p.class.stays())
        {
            self.index = self.peek(self.index);
        }
    }

    /// _PeekNextCursor 2977740.
    pub(crate) fn peek(&mut self, index: usize) -> usize {
        let class = self.points[index].class;
        class.next(&mut self.points, index)
    }

    pub(crate) fn target(&self, index: usize) -> Vec2 {
        let point = &self.points[index];
        point.class.target(point)
    }

    /// distToExit 297549C, estimated without a look at the points between.
    pub(crate) fn estimate(&self, stage: &Stage, position: Vec2) -> f32 {
        let (x, y) = (position.0 + self.offset.0, position.1 + self.offset.1);
        let ahead = self.points.iter().enumerate().skip(self.index);
        let point = ahead
            .filter(|(_, p)| p.class.moves())
            .map(|(i, _)| i)
            .next();
        let (map, target) = match point {
            // GetEstimatedDistToFinal 2978380.
            Some(i) => (RouteMap::Checkpoint(i), self.target(i)),
            // _GetEstimatedDistToFinalWithoutCheckpoints 2981EB0.
            None => (RouteMap::Target, self.data.end.center()),
        };
        let cell = GridPosition::from_vector_position(x, y);
        let Some(node) = self.node(stage, map, cell).filter(Node::valid) else {
            let (a, b) = target;
            return ((a - x) * (a - x) + (b - y) * (b - y)).sqrt();
        };
        let (a, b) = cell.center();
        let (dx, dy) = node.heading(cell);
        ((a - x) * dx + (b - y) * dy) + node.to_final as f32
    }

    /// GetContDirectionAfterEnd 2982B0C gives columns priority at corners.
    pub(crate) fn direction_after_exit(&self, stage: &Stage) -> Vec2 {
        let end = self.data.end;
        if end.col <= 0 {
            (-1.0, 0.0)
        } else if end.col as usize + 1 >= stage.map.width {
            (1.0, 0.0)
        } else if end.row <= 0 {
            (0.0, -1.0)
        } else if end.row as usize + 1 >= stage.map.height {
            (0.0, 1.0)
        } else {
            // SB10: an interior exit has no continuation, even with residual velocity.
            (0.0, 0.0)
        }
    }
}
