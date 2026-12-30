use super::*;
use crate::engine::{Blackboard, By, RangeRef};
use crate::entity::parse_direction;
use crate::math::{DIRECTIONS, within};
use crate::read::{Rule::Data, Unused};

#[derive(Debug)]
struct Cross {
    center: Option<f32>,
    skip: Option<String>,
    distance: Option<Distance>,
}

#[derive(Debug)]
struct Distance {
    max: f32,
    profile: u8,
    direction: bool,
    direct: bool,
}

pub(in crate::parts) fn cross(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    read(f, None)
}

pub(in crate::parts) fn cross_distance(
    f: &mut dyn Fields,
    _: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    let profile = if f.truth("_ignorePathCost")? {
        f.member(
            "_profile",
            &[("None", 0), ("IgnoreTrench", 1)],
            Data("require a PathCostProfile"),
        )? as u8
    } else {
        f.ignore(Unused::Native, &["_profile"]);
        0
    };
    let distance = Distance {
        max: f.real("_maxDist")?,
        profile,
        direction: f.truth("_checkDirection")?,
        direct: f.truth("_checkDirectDist")?,
    };
    read(f, Some(distance))
}

fn read(f: &mut dyn Fields, distance: Option<Distance>) -> Result<Arc<dyn RangeClass>> {
    let skip = if f.truth("_skipAdvancedValidateWithCondition")? {
        f.word("_conditionBuffKey")?.filter(|s| !s.is_empty())
    } else {
        f.ignore(Unused::Native, &["_conditionBuffKey"]);
        None
    };
    let center = f.truth("_ownerInCenter")?.then_some(f.real("_centerDist")?);
    Ok(Arc::new(Cross {
        center,
        skip,
        distance,
    }))
}

impl Cross {
    // 2A9E868/2A9EF38: column first. Only the tile overload deduplicates the center tile.
    fn axes(&self, b: &BattleController, r: &Range, at: Vec2, tiles: bool) -> Vec<GridPosition> {
        let origin = GridPosition::from_vector_position(at.0, at.1);
        if !b.on_map(origin) {
            return vec![];
        }
        if let Some(dist) = self.center {
            // _CheckOwnerInCenter 2A9ED10, MathUtil.CheckDistance 99EBEA4.
            let Some(owner) = r.owner.lock(b) else {
                return vec![];
            };
            let Some(tile) = b.root_tile(owner) else {
                return vec![];
            };
            let max = r
                .grid_board
                .as_ref()
                .and_then(|bb| bb.number("dist"))
                .unwrap_or(dist);
            if !within(b.ability_position(owner), tile.center(), max) {
                return vec![];
            }
        }
        (0..b.map().height as i32)
            .map(|row| GridPosition { row, ..origin })
            .chain(
                (0..b.map().width as i32)
                    .filter(|&col| !tiles || col != origin.col)
                    .map(|col| GridPosition { col, ..origin }),
            )
            .collect()
    }
}

impl RangeClass for Cross {
    // 2A9F890: SetBlackboard samples dist only when the center gate is enabled.
    fn set_board(&self, r: &mut Range, board: &Blackboard) {
        if self.center.is_some() {
            r.grid_board = Some(Arc::new(board.clone()));
        }
    }
    // 2A9E57C: CheckTargetIn is geometry alone, even for CrossTileRangeWithDist.
    fn holds(&self, _: &BattleController, _: &Range, from: Vec2, at: Vec2) -> bool {
        let a = GridPosition::from_vector_position(from.0, from.1);
        let c = GridPosition::from_vector_position(at.0, at.1);
        a.row == c.row || a.col == c.col
    }
    fn contains_target(&self, b: &BattleController, r: &RangeRef, target: InstanceId) -> bool {
        b.range_holds(r, b.grid(target).center())
    }
    fn find_tiles(&self, b: &BattleController, r: &Range, at: Vec2) -> Vec<GridPosition> {
        self.axes(b, r, at, true)
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        r: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let mut found = Vec::new();
        for tile in self.axes(b, r, at, false) {
            for id in b.units_on(tile) {
                // 2A9FA90: the conditional buff bypasses only options and the validator.
                if b.instance_uid(id) == 0 || !b.alive(id) || found.contains(&id) {
                    continue;
                }
                let skip = self
                    .skip
                    .as_ref()
                    .is_some_and(|key| b.enabled_buffs(id, key, By::Anyone).next().is_some());
                if (skip || ask.takes(b, id))
                    && self.distance.as_ref().is_none_or(|d| d.accepts(b, r, id))
                {
                    found.push(id);
                    if found.len() == MOST {
                        return Some(found);
                    }
                }
            }
        }
        Some(found)
    }
}

impl Distance {
    // WithDist.VerifyTargetInternal 2A9FD30: the path runs from the owner to the candidate.
    fn accepts(&self, b: &BattleController, r: &Range, id: InstanceId) -> bool {
        let Some(owner) = r.owner.lock(b) else {
            return false;
        };
        let from = b.grid(owner);
        let to = b.grid(id);
        let mode = if b.on_ground(owner) {
            MotionMode::Walk
        } else {
            MotionMode::Fly
        };
        let Some(path) = b.stage().path_distance(mode, to, from, self.profile) else {
            return false;
        };
        let (x, y) = ((to.col - from.col) as f32, (to.row - from.row) as f32);
        if self.direction {
            if !b.is_enemy(owner) {
                return false;
            }
            let (dx, dy) =
                DIRECTIONS[usize::from(parse_direction(b.enemy(owner).last_direction, 0.))];
            if (dx * y - dy * x).abs() > EPS || dx * x + dy * y <= EPS {
                return false;
            }
        }
        let path = path as f32;
        (!self.direct || (path - (x * x + y * y).sqrt()).abs() <= EPS)
            && (self.max < 0. || path <= self.max + EPS)
    }
}
