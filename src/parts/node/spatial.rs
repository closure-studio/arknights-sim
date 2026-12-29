//! Positions sampled at the action, not at target selection.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue as V, Fp, InstanceId,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::parse_direction;
use crate::math::{DIRECTIONS, EPS, Vec2, within};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;
#[derive(Clone, Copy, Debug)]
enum Judge {
    Equal,
    Opposite,
    Vertical,
    FaceTarget,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    None,
    Front,
    Back,
}

#[derive(Debug)]
enum Spatial {
    HitRange(Target),
    Facing {
        source: Target,
        target: Target,
        want: Face,
        same: Face,
        offset: f32,
    },
    Assign(Target, Option<(String, String)>),
    Manhattan {
        first: (String, String),
        second: (String, String),
        compare: Comparison,
        key: Option<String>,
        fallback: i32,
    },
    DefaultDirection(Target, i32, Option<String>),
    Direction(Target, Target, Judge),
    Distance(Target, Target, f32, Option<String>),
}

pub(in crate::parts) fn hit_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if o.bool("_includeSourceContext")? {
        return Err(o.reject(
            "_includeSourceContext",
            Data(
                "require context-free hit range; providers cannot receive source side and purpose",
            ),
        ));
    }
    o.ignore(Unused::Native, &["_sourceType", "_purposeMask"]);
    Ok(Box::new(Spatial::HitRange(target(o, "_targetType")?)))
}

pub(in crate::parts) fn facing(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mut face = |key| {
        one_of(
            o,
            key,
            &[
                ("NONE", Face::None),
                ("FRONT", Face::Front),
                ("BACK", Face::Back),
            ],
            Data("require a FaceType"),
        )
    };
    Ok(Box::new(Spatial::Facing {
        want: face("_faceType")?,
        same: face("_faceIfSameCol")?,
        source: target(o, "_source")?,
        target: target(o, "_target")?,
        offset: o.float("_targetColOffset")?,
    }))
}

// 315CFC8 / 9C8A42C: projectiles retain the launch position even if their source has moved.
fn source_position(b: &BattleController, s: &Snapshot) -> Vec2 {
    if let Some(p) = s.projectile {
        return b.shot(p).source_at;
    }
    s.modifier
        .source(b)
        .or(s.source)
        .map_or((0., 0.), |id| b.ability_position(id))
}

pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = if o.bool("_useConstLocationKey")? {
        o.ignore(Unused::Native, &["_gridRowKey", "_gridColKey"]);
        None
    } else {
        Some((
            o.string("_gridRowKey")?.into(),
            o.string("_gridColKey")?.into(),
        ))
    };
    Ok(Box::new(Spatial::Assign(target(o, "_targetType")?, keys)))
}
pub(in crate::parts) fn manhattan(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::Manhattan {
        first: (
            o.string("_firstGridRowKey")?.into(),
            o.string("_firstGridColKey")?.into(),
        ),
        second: (
            o.string("_secondGridRowKey")?.into(),
            o.string("_secondGridColKey")?.into(),
        ),
        compare: Comparison::read(o, "_condType")?,
        key: optional_key(o, "_compareValueKey")?,
        fallback: o.int("_compareValue")?,
    }))
}
pub(in crate::parts) fn default_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let dir = one_of(
        o,
        "_direction",
        &[("UP", 0), ("RIGHT", 1), ("DOWN", 2), ("LEFT", 3)],
        Data("require a cardinal direction"),
    )?;
    let key = if o.bool("_useBB")? {
        Some(o.string("_bbKey")?.into())
    } else {
        o.ignore(Unused::Native, &["_bbKey"]);
        None
    };
    Ok(Box::new(Spatial::DefaultDirection(
        target(o, "_target")?,
        dir,
        key,
    )))
}
pub(in crate::parts) fn direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let judge = one_of(
        o,
        "_judgeType",
        &[
            ("EQUAL", Judge::Equal),
            ("OPPOSITE", Judge::Opposite),
            ("VERTICAL", Judge::Vertical),
            ("FACE_TARGET", Judge::FaceTarget),
        ],
        Data("require a direction test"),
    )?;
    Ok(Box::new(Spatial::Direction(
        target(o, "_source")?,
        target(o, "_target")?,
        judge,
    )))
}
pub(in crate::parts) fn distance(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // 32E6C80: the position branch requires both floats, not a fallback when a key is missing.
    if o.bool("_checkCertainPosition")? {
        return Err(o.reject(
            "_checkCertainPosition",
            Data("require entity distance; cannot guarantee the board coordinates"),
        ));
    }
    o.ignore(Unused::Native, &["_rowKey", "_colKey"]);
    Ok(Box::new(Spatial::Distance(
        target(o, "_source")?,
        target(o, "_target")?,
        o.float("_radius")?,
        optional_key(o, "_radiusBbKey")?,
    )))
}

// 32DC894 / 2B78024: enemy body direction may have changed since the last move.
fn heading(b: &BattleController, id: InstanceId) -> Vec2 {
    if b.is_enemy(id) {
        DIRECTIONS[usize::from(parse_direction(b.enemy(id).last_direction, 0.))]
    } else {
        b.character(id).deployment()
    }
}

impl ActionNode for Spatial {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 32EB004: absence of a target is a pass, unlike the distance checks.
            Self::HitRange(who) => b.action_target(s, *who).is_none_or(|id| {
                let (x, y) = source_position(b, s);
                b.in_hit_range(
                    id,
                    None,
                    crate::stage::GridPosition::from_vector_position(x, y),
                )
            }),
            // 32DE258 / 26A4BFC: the switcher's current side, not the pose shown during a turn.
            Self::Facing {
                source,
                target,
                want,
                same,
                offset,
            } => {
                let (Some(a), Some(t)) = (b.action_target(s, *source), b.action_target(s, *target))
                else {
                    return false;
                };
                let col = b.grid(a).col;
                let dir = parse_direction(b.unit(t).face_to, 0.);
                let dx = offset * DIRECTIONS[usize::from(dir)].0;
                let other = b.grid(t).col.wrapping_add(dx as i32);
                let face = if col == other {
                    *same
                } else if (other < col) == b.unit(a).left {
                    Face::Front
                } else {
                    Face::Back
                };
                face == *want
            }
            // 33350AC: row precedes column even when the keys alias.
            Self::Assign(who, keys) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let p = b.grid(id);
                if let Some((r, c)) = keys {
                    b.write(board, r, V::Number(p.row as f32));
                    b.write(board, c, V::Number(p.col as f32));
                } else {
                    b.write(
                        board,
                        "location",
                        V::String(format!("({},{})", p.row, p.col)),
                    );
                }
                true
            }
            // 3361148: round each coordinate down before taking differences.
            Self::Manhattan {
                first,
                second,
                compare,
                key,
                fallback,
            } => {
                let bb = b.board(board);
                let get = |key: &str| bb.int(key).unwrap_or_default();
                let (r1, c1) = (get(&first.0), get(&first.1));
                let (r2, c2) = (get(&second.0), get(&second.1));
                let limit = key.as_ref().and_then(|k| bb.int(k)).unwrap_or(*fallback);
                let d = r1.abs_diff(r2).wrapping_add(c1.abs_diff(c2));
                compare.test(Fp::from(d as i32), Fp::from(limit))
            }
            // 32DC350: current direction, not faceTo.
            Self::DefaultDirection(who, dir, key) => b.operator(s, *who).is_some_and(|id| {
                let want = key
                    .as_ref()
                    .and_then(|k| b.board(board).int(k))
                    .unwrap_or(*dir);
                i32::from(b.unit(id).direction) == want
            }),
            // 32DC5F4 / 99EA740: FACE_TARGET uses map positions, not occupied tiles.
            Self::Direction(source, target, judge) => {
                let (Some(a), Some(t)) = (b.action_target(s, *source), b.action_target(s, *target))
                else {
                    return false;
                };
                let (x, y) = heading(b, a);
                let (u, v) = if matches!(judge, Judge::FaceTarget) {
                    let (p, q) = b.ability_position(a);
                    let (r, s) = b.ability_position(t);
                    (r - p, s - q)
                } else {
                    heading(b, t)
                };
                let dot = x * u + y * v;
                match judge {
                    Judge::Opposite => dot < -EPS,
                    Judge::Vertical => dot.abs() <= EPS,
                    Judge::Equal | Judge::FaceTarget => dot > EPS,
                }
            }
            // 32E6B38 / 99EBEA4 uses a float radius, not the FP range query.
            Self::Distance(source, target, radius, key) => {
                let Some(t) = b.action_target(s, *target) else {
                    return false;
                };
                let r = key
                    .as_ref()
                    .and_then(|k| b.board(board).number(k))
                    .unwrap_or(*radius);
                b.action_target(s, *source)
                    .is_some_and(|id| within(b.ability_position(id), b.ability_position(t), r))
            }
        }
    }
}
