//! Positions sampled at the action, not at target selection.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue as V, Fp, InstanceId,
    action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType},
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
enum Direction {
    Relative(Target),
    Unit(Target),
    Custom(i32),
}

#[derive(Debug)]
enum TileKeys {
    Grid(String, String),
    Position(String, String),
    Text(String),
}

#[derive(Debug)]
enum Spatial {
    RootTile(Target, bool, TileKeys),
    AttackRange {
        from: Target,
        to: Target,
        host: bool,
        overlap: bool,
    },
    RootInAttackRange(Target, Target),
    HitRange(Target, Option<Target>),
    FaceTo(Target, Target, bool),
    FaceDefault(Target, bool),
    FaceIdle(Target),
    RelativeDirection(Target, Target, String),
    MovesOnly(Target, bool),
    Turn {
        who: Target,
        key: Option<String>,
        fallback: i32,
        source: Option<Target>,
        face_only: bool,
        include_face: bool,
        force: bool,
    },
    Switch(Direction, [ActionList; 4]),
    Facing {
        source: Target,
        target: Target,
        want: Face,
        same: Face,
        offset: f32,
    },
    Ristar(Option<Target>),
    AssignDirection {
        who: Target,
        key: String,
        reverse: bool,
        linked: bool,
        face: bool,
    },
    Assign(Target, Option<(String, String)>),
    Manhattan {
        first: (String, String),
        second: (String, String),
        compare: Comparison,
        key: Option<String>,
        fallback: i32,
    },
    FaceDirection(Target, i32),
    DefaultDirection(Target, i32, Option<String>, bool),
    DirectionOffset {
        source: Target,
        target: Target,
        reverse: bool,
        except: bool,
        offset: crate::stage::GridPosition,
    },
    Direction(Target, Target, Judge),
    Distance(Target, Target, f32, Option<String>),
    CenterDistance(Target, Comparison, Fp),
    RootDistance(Target, Comparison, Fp),
}

pub(in crate::parts) fn moves_only(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::MovesOnly(
        target(o, "_ownerType")?,
        o.bool("_ignore")?,
    )))
}

pub(in crate::parts) fn switch(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let direction = Direction::Relative(target(o, "_targetType")?);
    branches(o, site, direction)
}

pub(in crate::parts) fn switch_direction(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let direction = if o.bool("_useCustomDirection")? {
        o.ignore(Unused::Native, &["_source"]);
        Direction::Custom(cardinal(o, true)?)
    } else {
        o.ignore(Unused::Native, &["_direction"]);
        Direction::Unit(target(o, "_source")?)
    };
    branches(o, site, direction)
}

fn branches(o: &mut Object<'_>, site: &mut Site<'_, '_>, direction: Direction) -> Node {
    let mut site = site.nested(false);
    // 334B6B4 / 32E5B18: gather in this order; FOUR_WAYS starts at up instead.
    let mut branch = |key| super::list(o.get(key)?, &mut site);
    let right = branch("_rightNodes")?;
    let left = branch("_leftNodes")?;
    let up = branch("_upNodes")?;
    let down = branch("_downNodes")?;
    Ok(Box::new(Spatial::Switch(
        direction,
        [up, right, down, left],
    )))
}

pub(in crate::parts) fn face_default(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::FaceDefault(
        target(o, "_target")?,
        o.bool("_force")?,
    )))
}
pub(in crate::parts) fn face_to(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::FaceTo(
        target(o, "_target")?,
        target(o, "_source")?,
        o.bool("_force")?,
    )))
}
pub(in crate::parts) fn turn(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if o.bool("_useSourceDirection")? {
        Some(target(o, "_directionSourceType")?)
    } else {
        o.ignore(Unused::Native, &["_directionSourceType"]);
        None
    };
    let (key, fallback) = if o.bool("_useDirectionFromBlackboard")? {
        o.ignore(Unused::Native, &["_direction"]);
        (Some(o.string("_directionKey")?.into()), 3) // 3349E18: missing key means LEFT.
    } else {
        o.ignore(Unused::Native, &["_directionKey"]);
        (None, cardinal(o, source.is_some())?)
    };
    let face_only = o.bool("_onlyChangeFace")?;
    let include_face = if face_only {
        o.ignore(Unused::Native, &["_includeFace"]);
        false
    } else {
        o.bool("_includeFace")?
    };
    Ok(Box::new(Spatial::Turn {
        who: target(o, "_targetType")?,
        key,
        fallback,
        source,
        face_only,
        include_face,
        force: o.bool("_force")?,
    }))
}

pub(in crate::parts) fn root_in_attack_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::RootInAttackRange(
        target(o, "_ownerType")?,
        target(o, "_targetType")?,
    )))
}

pub(in crate::parts) fn attack_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::AttackRange {
        from: target(o, "_sourceType")?,
        to: target(o, "_targetType")?,
        host: o.bool("_useSourceHost")?,
        overlap: o.bool("_useOverlap")?,
    }))
}

pub(in crate::parts) fn hit_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if o.bool("_includeSourceContext")? {
        // 32EAF94 passes sourceEntity, sourceSide, and purposeMask. None of the simulator's
        // providers (2BD3A90, 2BB8834, 2806EA0) read sourceSide or purposeMask; only
        // ActionPurposeProvider (313B964, absent) reads purposeMask.
        super::require(
            o,
            Data,
            super::wants! {
                "_sourceType": "\"SOURCE\"",
                "_purposeMask": "\"DAMAGE\"",
            },
        );
        Some(Target::Source)
    } else {
        o.ignore(Unused::Native, &["_sourceType", "_purposeMask"]);
        None
    };
    Ok(Box::new(Spatial::HitRange(
        target(o, "_targetType")?,
        source,
    )))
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

pub(in crate::parts) fn ristar(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if o.bool("_isAura")? {
        o.ignore(Unused::Native, &["_source"]);
        None
    } else {
        Some(target(o, "_source")?)
    };
    Ok(Box::new(Spatial::Ristar(source)))
}

pub(in crate::parts) fn face_idle(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::FaceIdle(target(o, "_target")?)))
}

pub(in crate::parts) fn relative_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::RelativeDirection(
        target(o, "_sourceType")?,
        target(o, "_targetType")?,
        o.string("_blackboardKey")?.into(),
    )))
}

pub(in crate::parts) fn assign_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let linked = o.bool("_fromTokenOrHost")?;
    let face = if linked {
        o.ignore(Unused::Native, &["_useFaceLOrR"]);
        false
    } else {
        o.bool("_useFaceLOrR")?
    };
    Ok(Box::new(Spatial::AssignDirection {
        who: target(o, "_targetType")?,
        key: o.string("_blackboardKey")?.into(),
        reverse: o.bool("_isReverse")?,
        linked,
        face,
    }))
}

pub(in crate::parts) fn root_tile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = if !o.bool("_assignGridPosition")? {
        o.ignore(
            Unused::Native,
            &["_assignAsString", "_bbKey", "_colKey", "_rowKey"],
        );
        TileKeys::Position(o.string("_xKey")?.into(), o.string("_yKey")?.into())
    } else if o.bool("_assignAsString")? {
        o.ignore(Unused::Native, &["_colKey", "_rowKey", "_xKey", "_yKey"]);
        TileKeys::Text(o.string("_bbKey")?.into())
    } else {
        o.ignore(Unused::Native, &["_bbKey", "_xKey", "_yKey"]);
        TileKeys::Grid(o.string("_colKey")?.into(), o.string("_rowKey")?.into())
    };
    Ok(Box::new(Spatial::RootTile(
        target(o, "_targetType")?,
        o.bool("_assignTargetTokenOrHost")?,
        keys,
    )))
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
// SharedConsts.DIRECTION_DIC 99E13A0–99E13DC, in FOUR_WAYS order.
pub(super) fn direction_index(name: &str) -> Option<usize> {
    ["UP", "RIGHT", "DOWN", "LEFT"]
        .iter()
        .position(|&d| d == name)
}
pub(super) fn cardinal(o: &mut Object<'_>, from_source: bool) -> Result<i32> {
    match o.string("_direction")? {
        "E_NUM" if from_source => Ok(4),
        name => direction_index(name)
            .map(|d| d as i32)
            .ok_or_else(|| o.reject("_direction", Data("require a cardinal direction"))),
    }
}
pub(in crate::parts) fn face_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::FaceDirection(
        target(o, "_target")?,
        cardinal(o, false)?,
    )))
}
pub(in crate::parts) fn default_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read_direction(o, false)
}
pub(in crate::parts) fn enemy_direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read_direction(o, true)
}
fn read_direction(o: &mut Object<'_>, enemy: bool) -> Node {
    let dir = cardinal(o, false)?;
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
        enemy,
    )))
}
pub(in crate::parts) fn direction_offset(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Spatial::DirectionOffset {
        source: target(o, "_source")?,
        target: target(o, "_target")?,
        reverse: o.bool("_targetToSource")?,
        except: o.bool("_exceptThisOffset")?,
        offset: crate::stage::level::grid(o.get("_offset")?)?,
    }))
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
pub(in crate::parts) fn center_distance(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let distance = o.float("_distance")?;
    Ok(Box::new(Spatial::CenterDistance(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        Fp::from_float(distance * distance),
    )))
}

pub(in crate::parts) fn root_distance(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let distance = o.float("_distance")?;
    Ok(Box::new(Spatial::RootDistance(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        Fp::from_float(distance * distance),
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
        from: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 33586F4: not the cursor used to trace a temporary target.
            Self::MovesOnly(who, ignore) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let at = b.main_cursor(id);
                if b.has_cursor(at) {
                    b.cursor_mut(at).set_moves_only(*ignore);
                }
                true
            }
            // 3255518 asks the target to turn towards the source, not vice versa.
            // 3254F4C: return success even when FaceToDirection leaves the pose unchanged.
            Self::FaceDefault(who, force) => b.operator(s, *who).is_some_and(|id| {
                b.face_direction(id, *force);
                true
            }),
            // 32551A0: the character need not actually turn (2B67BB8).
            Self::FaceIdle(who) => b.operator(s, *who).is_some_and(|id| {
                b.try_face_idle(id);
                true
            }),
            // 31A358C: exactly one nonzero grid component; GRID_FOUR_WAYS (41563C8).
            Self::RelativeDirection(source, target, key) => {
                let (Some(a), Some(z)) = (b.action_target(s, *source), b.action_target(s, *target))
                else {
                    return false;
                };
                let (a, z) = (b.grid(a), b.grid(z));
                if key.is_empty() || (a.row == z.row) == (a.col == z.col) {
                    return false;
                }
                let delta = (
                    z.col.wrapping_sub(a.col) as f32,
                    z.row.wrapping_sub(a.row) as f32,
                );
                b.write(board, key, V::Number(parse_direction(delta, 0.).into()));
                true
            }
            Self::FaceTo(who, source, force) => {
                let (Some(id), Some(from)) =
                    (b.action_target(s, *who), b.action_target(s, *source))
                else {
                    return false;
                };
                let [x, y, _] = b.root_position(from);
                b.face_point(id, (x, y), *force);
                true
            }
            Self::Turn {
                who,
                key,
                fallback,
                source,
                face_only,
                include_face,
                force,
            } => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let mut dir = key
                    .as_ref()
                    .and_then(|k| b.board(board).int(k))
                    .unwrap_or(*fallback);
                if let Some(other) = source.and_then(|t| b.action_target(s, t)) {
                    dir = b.unit(other).direction.into();
                }
                let Some(&to) = DIRECTIONS.get(dir as usize) else {
                    return false;
                };
                if *face_only {
                    b.face_to(id, to, *force, false);
                } else if *include_face {
                    b.set_body_and_face_direction(id, to, *force);
                } else {
                    b.set_body_direction(id, dir as u8, *force);
                }
                true
            }
            Self::Switch(direction, branches) => {
                let dir = match direction {
                    Direction::Relative(who) => {
                        let Some(id) = b.action_target(s, *who) else {
                            return false;
                        };
                        let (x, y) = source_position(b, s);
                        let (u, v) = b.ability_position(id);
                        let delta = (x - u, y - v);
                        // 334B5E4: reject exact coincidence, not a radius around the target.
                        if delta == (0., 0.) {
                            return false;
                        }
                        parse_direction(delta, 0.) as usize
                    }
                    // 32E59A8: body direction, not face vector or last movement.
                    Direction::Unit(who) => {
                        let Some(id) = b.action_target(s, *who) else {
                            return false;
                        };
                        b.unit(id).direction as usize
                    }
                    Direction::Custom(dir) => *dir as usize,
                };
                branches
                    .get(dir)
                    .is_some_and(|list| b.run_actions(list, board, from, s))
            }
            // 31A4698/31A4970: the registered root tile, not the cell under the unit.
            Self::RootTile(who, linked, keys) => {
                let Some(mut id) = b.action_target(s, *who) else {
                    return false;
                };
                if *linked {
                    if !b.is_character(id) {
                        return false;
                    }
                    let Some(first) = b.token_or_host(id).next() else {
                        return false;
                    };
                    id = first;
                }
                let Some(at) = b.any_unit(id).and_then(|_| b.root_tile(id)) else {
                    return false;
                };
                match keys {
                    TileKeys::Grid(col, row) => {
                        b.write(board, col, V::Number(at.col as f32));
                        b.write(board, row, V::Number(at.row as f32));
                    }
                    TileKeys::Position(x, y) => {
                        let (u, v) = at.center();
                        b.write(board, x, V::Number(u));
                        b.write(board, y, V::Number(v));
                    }
                    TileKeys::Text(key) => {
                        b.write(board, key, V::String(format!("({},{})", at.row, at.col)))
                    }
                }
                true
            }
            // 32FAF3C / 2BC6FDC: current display tiles, not a selector or collider check.
            Self::RootInAttackRange(owner, target) => {
                let unit = |who| {
                    b.action_target(s, who)
                        .filter(|&id| b.any_unit(id).is_some())
                };
                let (Some(owner), Some(target)) = (unit(*owner), unit(*target)) else {
                    return false;
                };
                let tiles = b.attack_range_tiles(target, false);
                b.root_tile(owner).is_some_and(|tile| tiles.contains(&tile))
            }
            // 32E7A80 / 32E8240: use the mode's geometry and options, not the selector's validator or count.
            Self::AttackRange {
                from,
                to,
                host,
                overlap,
            } => {
                let from = b.action_target(s, *from);
                // 32E7CF0-32E7D14: with the host the source must be a token that has one.
                let from = if *host {
                    from.and_then(|id| b.fetch_host(id))
                } else {
                    from
                };
                let (Some(from), Some(to)) = (from, b.action_target(s, *to)) else {
                    return false;
                };
                if !overlap {
                    // 32E80C8: where the target stands, without the options of the selector.
                    return b
                        .mode_selector(from)
                        .is_some_and(|sel| b.selector_holds(&sel, to));
                }
                let (Some(owner), Some(other)) = (b.any_unit(from), b.any_unit(to)) else {
                    return false;
                };
                if owner.map_layer != other.map_layer {
                    return false;
                }
                let Some(sel) = b.mode_selector(from) else {
                    return false;
                };
                let sel = b.selector(&sel);
                let (Some(range), Some(options)) = (sel.range.clone(), sel.options.clone()) else {
                    return false;
                };
                let ask = crate::engine::Ask {
                    options: &options,
                    by: None,
                };
                b.find_in_range(&range, b.ability_position(from), &ask)
                    .is_some_and(|ids| ids.contains(&to))
            }
            // 32EB004: absence of a target is a pass, unlike the distance checks.
            Self::HitRange(who, source) => b.action_target(s, *who).is_none_or(|id| {
                let (x, y) = source_position(b, s);
                let by = source.and_then(|from| b.action_target(s, from));
                b.in_hit_range(
                    id,
                    by,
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
            // 3259E88: only the aura looks up a fresh counter instead of writing to its own board.
            Self::Ristar(source) => {
                use crate::parts::unit::ristar::{Hits, first_counter, refresh_count};
                let Some(id) = s.target.filter(|&t| {
                    b.any_unit(t)
                        .is_some_and(|u| u.own.find::<Hits>().is_some())
                }) else {
                    return false;
                };
                let towards = |from| {
                    let (x, y) = b.ability_position(id);
                    let (sx, sy) = b.ability_position(from);
                    parse_direction((x - sx, y - sy), 0.)
                };
                let key = "ally_source_direction";
                let Some(source) = source else {
                    let Some(from) = s.source else { return false };
                    let Some(counter) =
                        first_counter(b, id).and_then(|f| b.unit(id).buffs.board(f.uid).cloned())
                    else {
                        return false;
                    };
                    b.write(Some(&counter), key, V::Number(towards(from).into()));
                    return true;
                };
                let Some(from) = b.action_target(s, *source) else {
                    return false;
                };
                let direction = if b.is_enemy(from) {
                    let dir = if let Some(p) = s.projectile {
                        let shot = b.shot(p);
                        let [x, y, _] = shot.position;
                        parse_direction((x - shot.start_at.0, y - shot.start_at.1), 0.)
                    } else {
                        towards(from)
                    };
                    b.write(board, "hit_count", V::Number(0.));
                    refresh_count(b, id, false);
                    dir
                } else {
                    b.unit(from).direction
                };
                b.write(board, key, V::Number(direction.into()));
                true
            }
            // 33350AC: row precedes column even when the keys alias.
            Self::AssignDirection {
                who,
                key,
                reverse,
                linked,
                face,
            } => {
                let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let Some(unit) = b.any_unit(id) else {
                    return false;
                };
                let mut dir = if *linked {
                    if !b.is_character(id) {
                        return false;
                    }
                    let Some(first) = b.token_or_host(id).next() else {
                        return false;
                    };
                    // 31A3F14–F94: reversal uses the original, but still requires the link.
                    if *reverse {
                        unit.direction
                    } else {
                        b.unit(first).direction
                    }
                } else if *face {
                    // 31A405C, 26A4CC8: horizontal face, not the deployment direction.
                    if unit.left { 3 } else { 1 }
                } else {
                    unit.direction
                };
                if *reverse && dir < 4 {
                    dir = (dir + 2) % 4;
                }
                b.write(board, key, V::Number(dir.into()));
                true
            }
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
            // 32DDE70 / 27AF994: sample the face vector, not the body or sprite.
            Self::FaceDirection(who, dir) => b
                .action_target(s, *who)
                .and_then(|id| b.any_unit(id))
                .is_some_and(|u| i32::from(parse_direction(u.face_to, 0.)) == *dir),
            // 32DC350 / 32DD8B0: current direction, not faceTo.
            Self::DefaultDirection(who, dir, key, enemy) => {
                b.action_target(s, *who).is_some_and(|id| {
                    if b.is_enemy(id) != *enemy {
                        return false;
                    }
                    let want = key
                        .as_ref()
                        .and_then(|k| b.board(board).int(k))
                        .unwrap_or(*dir);
                    i32::from(b.unit(id).direction) == want
                })
            }
            // 3277760 / 415620C: rotate the grid difference into the chosen body direction.
            Self::DirectionOffset {
                source,
                target,
                reverse,
                except,
                offset,
            } => {
                let (Some(a), Some(t)) = (b.action_target(s, *source), b.action_target(s, *target))
                else {
                    return false;
                };
                let (from, to) = if *reverse { (t, a) } else { (a, t) };
                let (x, y) = b.grid(from).center();
                let (u, v) = b.grid(to).center();
                let delta = crate::engine::turned_up((u - x, v - y), b.unit(from).direction);
                (delta == offset.center()) ^ except
            }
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
            // 32E6ED8–70A8: round coordinates in FP, but subtract and square in float.
            Self::CenterDistance(who, compare, limit) => {
                b.action_target(s, *who).is_some_and(|id| {
                    let (x, y) = b.ability_position(id);
                    let dx = x - Fp::from_float(x).round().as_float();
                    let dy = y - Fp::from_float(y).round().as_float();
                    compare.test(Fp::from_float(dx * dx + dy * dy), *limit)
                })
            }
            // 3361488–16D8: the squared limit is the left operand, not the displacement.
            Self::RootDistance(who, compare, limit) => b.action_target(s, *who).is_some_and(|id| {
                let Some(root) = b.root_tile(id) else {
                    return false;
                };
                let (x, y) = b.ability_position(id);
                let (a, c) = root.center();
                let (dx, dy) = (a - x, c - y);
                compare.test(*limit, Fp::from_float(dx * dx + dy * dy))
            }),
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
