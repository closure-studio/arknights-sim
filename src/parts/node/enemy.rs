use super::{Site, one_of, target};
use crate::engine::{
    BattleController,
    ability::Channel,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::parts::ability::read::durbus::PassengerAction;
use crate::read::{Fields, Object, Result, Rule::Data, Unused, every};
use crate::stage::{GridPosition, map::MotionMode, prefab::BlockCondition};

mod blink;
mod enemy_force_trace_position;
mod insert_checkpoint_in_runtime_route;
pub(in crate::parts) use blink::location;
pub(in crate::parts) use blink::read as blink;
pub(in crate::parts) use enemy_force_trace_position::read as force_trace;
pub(in crate::parts) use insert_checkpoint_in_runtime_route::read as insert;
#[cfg(test)]
mod tests;

type Node = Result<Box<dyn ActionNode>>;
#[derive(Debug)]
struct Command(ActionTargetType, Action);
#[derive(Debug)]
enum Action {
    Move(String, String, f32, String),
    Endpoint(Option<(String, String)>),
    Swap(String, bool),
    SkipWait(bool),
    Remove,
    Interrupt,
    Profile(u8, bool),
    Block(BlockCondition),
    Motion(Option<i32>),
    UpdateTile(bool),
    CheckTracing,
    CheckPoint(String, i32, bool),
    Current(Vec<i32>),
    CheckAbility(String),
    PropLike(bool),
    StopTrace,
    HeightAtOnce,
    MarkHeight,
    AdjustHeight(f32, bool),
    Passable(MotionMode),
    MoveDirection(MotionMode, f32),
    SkillReady(String, bool),
    ForceTrace(enemy_force_trace_position::Trace),
    Release,
    Passengers(Option<String>, PassengerAction),
    KillToken(Option<String>),
    Height {
        key: String,
        offset: f32,
        set: bool,
        instant: bool,
    },
    RootHeight(bool),
    Friction(Option<f32>),
    Volume(i32, bool),
    Transport(ActionTargetType, bool),
    RouteToTarget(ActionTargetType),
    Nearest {
        start: bool,
        independent: bool,
    },
    Preview(bool),
    Skill(Trigger),
    ResetSkill {
        name: String,
        active: bool,
        wait: Option<bool>,
    },
    ForceTile(ForceTile),
    Blink(blink::Blink),
}
#[derive(Debug)]
struct ForceTile {
    keys: Option<(String, String)>,
    immune: bool,
    release: bool,
    nearest: bool,
    offset_key: Option<String>,
    offset: f32,
    inner: f32,
    disable_pulls: bool,
}

pub(in crate::parts) fn force_tile(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = if v.bool("_useSnapshotTile")? {
        v.ignore(Unused::Native, &["_rowKey", "_colKey"]);
        None
    } else {
        Some((v.string("_rowKey")?.into(), v.string("_colKey")?.into()))
    };
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::ForceTile(ForceTile {
            keys,
            immune: v.bool("_checkTeleportImmune")?,
            release: v.bool("_releaseFromBlocker")?,
            nearest: v.bool("_findNearestPassableTile")?,
            offset_key: super::optional_key(v, "_randomOffsetKey")?,
            offset: v.float("_randomOffset")?,
            inner: v.float("_randomOffsetInnerRange")?,
            disable_pulls: v.bool("_disableCurrentStillPull")?,
        }),
    )))
}

pub(in crate::parts) fn passengers(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    super::require(
        v,
        Data,
        super::wants! { "_releaseOnProjectileCurrentPos": "false" },
    );
    let action = PassengerAction::Release {
        last: v.bool("_releaseLastOnly")?,
        marked: v.bool("_releaseMarkedOnly")?,
        trace: v.bool("_releaseOnProjectileTracePos")?,
    };
    bus_action(v, action)
}

fn bus_action(v: &mut Object<'_>, action: PassengerAction) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::Passengers(super::optional_key(v, "_abilityName")?, action),
    )))
}

pub(in crate::parts) fn check_passengers(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // 32FE110–16C: marking takes precedence over changing the search gate.
    let action = if v.bool("_markCurrentPassengers")? {
        v.ignore(
            Unused::Native,
            &["_setSearchPassengersStatus", "_searchPassengersStatus"],
        );
        PassengerAction::Mark
    } else if v.bool("_setSearchPassengersStatus")? {
        PassengerAction::Search(v.bool("_searchPassengersStatus")?)
    } else {
        v.ignore(Unused::Native, &["_searchPassengersStatus"]);
        PassengerAction::Check
    };
    bus_action(v, action)
}

pub(in crate::parts) fn kill_passengers(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let last = v.bool("_killLastPassenger")?;
    bus_action(v, PassengerAction::Kill(last))
}

pub(in crate::parts) fn grid(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Move(
            v.string("_rowKey")?.into(),
            v.string("_colKey")?.into(),
            v.float("_randomReachOffset")?,
            v.string("_randomReachOffsetKey")?.into(),
        ),
    )))
}
pub(in crate::parts) fn endpoint(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = if v.bool("_revertToDefault")? {
        v.ignore(Unused::Native, &["_rowKey", "_colKey"]);
        None
    } else {
        Some((v.string("_rowKey")?.into(), v.string("_colKey")?.into()))
    };
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Endpoint(keys),
    )))
}
pub(in crate::parts) fn skip_wait(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::SkipWait(v.bool("_useSkipInsteadOfSetToZero")?),
    )))
}
pub(in crate::parts) fn swap(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::Swap(v.string("_envSystemKey")?.into(), v.bool("_restoreCache")?),
    )))
}
pub(in crate::parts) fn interrupt(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::Interrupt,
    )))
}
pub(in crate::parts) fn remove(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(target(v, "_target")?, Action::Remove)))
}
pub(in crate::parts) fn profile(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let which = one_of(
        v,
        "_profile",
        &[("None", 0), ("IgnoreTrench", 1)],
        Data("require a PathCostProfile"),
    )?;
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Profile(which, v.bool("_enable")?),
    )))
}
pub(in crate::parts) fn block(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let kind = one_of(
        v,
        "_type",
        &[
            ("NONE", 0),
            ("BUFF_KEY_PAIR_OR", 1),
            ("BUFF_KEY_MATCH_AND", 2),
            ("FILTER_TAGS", 3),
        ],
        Data("require a SpecialBlockCondition type"),
    )?;
    let pairs = every(v.get("_buffKeyPairs")?.indexed()?.map(|pair| {
        let mut pair = pair.object()?;
        let keys = [
            pair.string("blockeeBuffKey")?.into(),
            pair.string("blockerBuffKey")?.into(),
        ];
        pair.close();
        Ok(keys)
    }))?;
    let condition = BlockCondition::new(kind, pairs, v.words("_filterTags")?);
    Ok(Box::new(Command(
        target(v, "_enemy")?,
        Action::Block(condition),
    )))
}
pub(in crate::parts) fn check_ability(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::CheckAbility(v.string("_abilityName")?.into()),
    )))
}
pub(in crate::parts) fn current(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let kinds = v.members(
        "_checkpointTypes",
        &[("WAIT_FOR_SECONDS", 1)],
        Data("require WAIT_FOR_SECONDS checkpoints"),
    )?;
    Ok(Box::new(Command(
        ActionTargetType::BuffOwner,
        Action::Current(kinds),
    )))
}

pub(in crate::parts) fn checkpoint(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = v
        .get("_indexBbKey")?
        .nullable_string()?
        .unwrap_or("check_point");
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::CheckPoint(
            key.into(),
            v.int("_checkPointIndex")?,
            v.bool("_backToFront")?,
        ),
    )))
}

pub(in crate::parts) fn check_tracing(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::CheckTracing,
    )))
}

pub(in crate::parts) fn stop_trace(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(target(v, "_target")?, Action::StopTrace)))
}

pub(in crate::parts) fn mark_height(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::MarkHeight,
    )))
}
pub(in crate::parts) fn adjust_height(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::AdjustHeight(v.float("_newHeight")?, v.bool("_isDelta")?),
    )))
}
fn mode(v: &mut Object<'_>, key: &'static str) -> Result<MotionMode> {
    one_of(
        v,
        key,
        &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
        Data("require WALK or FLY"),
    )
}
pub(in crate::parts) fn passable(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::Passable(mode(v, "_motionModeToCheck")?),
    )))
}
pub(in crate::parts) fn move_direction(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::MoveDirection(mode(v, "_motionMode")?, v.float("_randomOffset")?),
    )))
}
pub(in crate::parts) fn skill_ready(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::SkillReady(
            super::optional_key(v, "_skillName")?.unwrap_or_default(),
            v.bool("_checkSkillActive")?,
        ),
    )))
}

// 3213730: step from the actual position; only the fallback starts at the tile centre.
fn next_tile(
    map: &crate::stage::map::TileMap,
    root: GridPosition,
    (x, y): crate::math::Vec2,
    mode: MotionMode,
) -> Option<GridPosition> {
    let (a, b) = root.center();
    let (dx, dy) = crate::math::norm((x - a, y - b));
    let sign = |v: f32| if v > 0. { 1. } else { -1. };
    let at = if dx.abs() >= dy.abs() {
        GridPosition::from_vector_position(x + sign(dx), y)
    } else {
        GridPosition::from_vector_position(x, y + sign(dy))
    };
    std::iter::once(at)
        .chain(crate::stage::map::FOUR.map(|(row, col)| GridPosition {
            row: root.row + row,
            col: root.col + col,
        }))
        .find(|&at| !map.obstructs(at, mode))
}

pub(in crate::parts) fn height_at_once(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let who = target(v, "_target")?;
    Ok(Box::new(Command(who, Action::HeightAtOnce)))
}

// ClearTraceIfExist 2B8357C → MarkReached 297D884, without allocating a trace cursor.
fn clear_trace(b: &mut BattleController, id: crate::engine::InstanceId) {
    use crate::entity::cursor::{At, Slot};
    let at = At {
        id,
        slot: Slot::Trace,
    };
    if b.has_cursor(at) {
        b.cursor_mut(at).marked = true;
    }
}

pub(in crate::parts) fn update_tile(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::UpdateTile(v.bool("_force")?),
    )))
}
pub(in crate::parts) fn release(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(target(v, "_target")?, Action::Release)))
}
pub(in crate::parts) fn kill_token(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::KillToken(super::optional_key(v, "_filterId")?),
    )))
}
pub(in crate::parts) fn motion(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mode = if v.bool("_resetToDefault")? {
        v.ignore(Unused::Native, &["_motionMode"]);
        None
    } else {
        Some(one_of(
            v,
            "_motionMode",
            &[("WALK", 0), ("FLY", 1)],
            Data("require a MotionMode"),
        )?)
    };
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Motion(mode),
    )))
}
#[derive(Debug)]
struct Trigger {
    name: String,
    active: bool,
    ready: bool,
    to: ActionTargetType,
    interrupt: bool,
    unless_expected: bool,
    assign: bool,
    find: bool,
    clear: bool,
    direct: bool,
}
pub(in crate::parts) fn prop_like(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::PropLike(v.bool("_CheckIsInPropLikeState")?),
    )))
}

pub(in crate::parts) fn reset_skill(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let wait = if v.bool("_onlyResetCD")? {
        Some(v.bool("_waitFirstPeriod")?)
    } else {
        v.ignore(Unused::Native, &["_waitFirstPeriod"]);
        None
    };
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::ResetSkill {
            name: super::optional_key(v, "_skillName")?.unwrap_or_default(),
            active: v.bool("_checkSkillActive")?,
            wait,
        },
    )))
}

pub(in crate::parts) fn skill(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_ownerType")?,
        Action::Skill(Trigger {
            // 33686D4: skill_name can supply the entire name when the serialized default is null.
            name: super::optional_key(v, "_skillName")?.unwrap_or_default(),
            active: v.bool("_checkSkillActive")?,
            ready: v.bool("_checkSkillReady")?,
            to: target(v, "_targetType")?,
            interrupt: v.bool("_interruptCurAbility")?,
            unless_expected: v.bool("_interruptCurAbilityUnlessItIsExpectedAbility")?,
            assign: v.bool("_assignCombatAbility")?,
            find: v.bool("_forceFindTargetBySkillSelector")?,
            clear: v.bool("_clearPalsyingBuffBeforeTrigger")?,
            direct: v.bool("_tryCastDirectlyWhenNoTarget")?,
        }),
    )))
}
pub(in crate::parts) fn height(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Height {
            key: v.string("_blackboardKey")?.into(),
            offset: v.float("_offset")?,
            set: v.bool("isSet")?,
            instant: v.bool("_instant")?,
        },
    )))
}
pub(in crate::parts) fn root_height(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::RootHeight(v.bool("_instant")?),
    )))
}
pub(in crate::parts) fn friction(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let value = if v.bool("_restoreFrictionFactor")? {
        v.ignore(Unused::Native, &["_frictionFactor"]);
        None
    } else {
        Some(v.float("_frictionFactor")?)
    };
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Friction(value),
    )))
}
pub(in crate::parts) fn volume(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::Volume(v.int("_additionVolume")?, v.bool("_isMinus")?),
    )))
}
pub(in crate::parts) fn transport(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_targetType")?,
        Action::Transport(target(v, "_sourceType")?, v.bool("_isBidirectional")?),
    )))
}
pub(in crate::parts) fn route_to_target(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::RouteToTarget(target(v, "_enemy")?),
    )))
}
pub(in crate::parts) fn nearest(v: &mut Object<'_>, start: bool) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Nearest {
            start,
            independent: start && v.bool("_useIndependentRoute")?,
        },
    )))
}
pub(in crate::parts) fn preview(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::Preview(v.bool("_targetAsStart")?),
    )))
}
impl ActionNode for Command {
    fn allowed_source(&self) -> SourceType {
        if matches!(self.1, Action::Nearest { .. } | Action::RouteToTarget(_)) {
            crate::engine::action::BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return matches!(self.1, Action::MarkHeight);
        };
        let bb = || b.board(board);
        let grid = |row: &str, col: &str| {
            Some(GridPosition {
                row: bb().int(row)?,
                col: bb().int(col)?,
            })
        };
        match &self.1 {
            Action::Motion(mode) => {
                let mode = match mode.map(|m| bb().int("motion").unwrap_or(m)) {
                    None => None,
                    Some(0) => Some(MotionMode::Walk),
                    Some(1) => Some(MotionMode::Fly),
                    _ => return false,
                };
                b.change_motion(id, mode);
            }
            // 32584A4 / 2B83780: reconstruct the main route, discarding checkpoints.
            Action::RouteToTarget(who) => {
                let Some(enemy) = b.action_target(s, *who).filter(|&e| b.is_enemy(e)) else {
                    return false;
                };
                let Some(end) = b.any_unit(id).and_then(|_| b.root_tile(id)) else {
                    return false;
                };
                b.reconstruct_route(enemy, end, Vec::new());
            }
            // 32FE048 / 32FE408 / 32FE61C: lookup on the unit, not the snapshot ability.
            Action::Passengers(name, action) => {
                let name = bb().text("ability_name").or(name.as_deref());
                let ability = name
                    .filter(|n| !n.is_empty() && b.any_unit(id).is_some())
                    .and_then(|n| b.named_ability(id, n));
                return ability.is_some_and(|a| action.run(b, &a, s.projectile));
            }
            Action::Passable(mode) => {
                return b
                    .root_tile(id)
                    .is_some_and(|at| b.map().passable(at, *mode));
            }
            Action::AdjustHeight(height, delta) if b.is_character(id) => {
                let c = b.character_mut(id);
                c.set_height(if *delta { c.height + height } else { *height }, false);
            }
            Action::MarkHeight if !b.is_enemy(id) => return true,
            _ if !b.is_enemy(id) => return false,
            Action::AdjustHeight(height, delta) => {
                let height = if *delta {
                    b.enemy(id).high + height
                } else {
                    *height
                };
                b.set_height_offset(id, -height, false);
            }
            Action::MoveDirection(mode, radius) => {
                let Some(at) = b
                    .root_tile(id)
                    .and_then(|root| next_tile(b.map(), root, b.enemy(id).map_position(), *mode))
                else {
                    return false;
                };
                let rng = b.random_imp();
                let offset = (
                    rng.range_float(-radius, *radius),
                    rng.range_float(-radius, *radius),
                );
                b.move_route_target(id, at, offset);
            }
            Action::SkillReady(name, active) => {
                let name = bb().text("skill_name").unwrap_or(name);
                return !name.is_empty()
                    && b.find_enemy_skill(id, name, *active)
                        .is_some_and(|i| b.enemy_skill_available(id, i));
            }
            // 32E15C0/32E15F0: the mode gate is optional, the class check is not.
            Action::PropLike(check) => {
                let unit = b.unit(id);
                return unit.class.is_prop_like(unit.mode, *check);
            }
            // 32CCB34: the BB only gates the check; 32CCCF4 reloads the serialized name.
            Action::CheckAbility(name) => {
                return !bb().text("ability_name").unwrap_or(name).is_empty()
                    && b.last_attack_or_combat(id)
                        .is_some_and(|a| b.ability(a).meta.name.as_ref() == name);
            }
            // 32DFD00: slot 227, including the trace ability override (2B7DA1C).
            // 32DF404 / 297C594: past the last checkpoint the main cursor reports INVALID.
            Action::Current(kinds) => {
                let at = b.main_cursor(id);
                if !b.has_cursor(at) {
                    return false;
                }
                let c = b.cursor(at);
                return kinds.contains(&c.points.get(c.index).map_or(11, |p| p.data.kind));
            }
            // 32E0C1C: the main cursor index itself is compared to the one-based request.
            Action::CheckPoint(key, default, back) => {
                let at = b.main_cursor(id);
                if !b.has_cursor(at) {
                    return false;
                }
                let cursor = b.cursor(at);
                let count = cursor.data.checkpoints.len() as i32;
                let n = board.and_then(|_| bb().int(key)).unwrap_or(*default);
                return (1..=count).contains(&n)
                    && cursor.index as i32 == if *back { count - n + 1 } else { n };
            }
            Action::CheckTracing => return b.uses_trace_cursor(id),
            // 3364A44: a missing cursor is still success.
            Action::StopTrace => clear_trace(b, id),
            // 3351800 → 2BA169C: the next tick takes the height without steps.
            Action::HeightAtOnce | Action::MarkHeight => b.enemy_mut(id).height.at_once = true,
            Action::ForceTrace(trace) => return trace.execute(b, id, s, board),
            // 3346694 → 2B78BB0: replaces the condition until enemy reset, not buff end.
            Action::Block(condition) => b.enemy_mut(id).block_condition.clone_from(condition),
            // 336557C, 3343B70. The latter also kills an unfinished block slide.
            Action::UpdateTile(force) => b.update_current_tile(id, *force),
            Action::Release => b.release_from_blocker(id),
            // 32C99F8: re-read the live table after each suicide, including its callbacks.
            Action::KillToken(key) => {
                let mut i = 0;
                while let Some(&enemy) = b.tables().of_type(true).get(i) {
                    if b.alive(enemy)
                        && b.enemy(enemy).host_uid == b.instance_uid(id)
                        && key
                            .as_ref()
                            .is_none_or(|key| key == b.enemy(enemy).prefab_key())
                    {
                        b.suicide(enemy, false, true);
                    }
                    i += 1;
                }
            }
            // 334C024 / 2B7D810: the main cursor, even when movement follows a trace.
            Action::SkipWait(skip) => {
                let at = b.main_cursor(id);
                return b.has_cursor(at) && crate::parts::checkpoint::skip_wait(b, at, *skip);
            }
            Action::Blink(blink) => return blink.execute(b, id, board),
            Action::Height {
                key,
                offset,
                set,
                instant,
            } => {
                let delta = bb().number(key).unwrap_or(*offset);
                let z = if *set {
                    delta
                } else {
                    b.enemy(id).height.target - delta
                };
                b.set_height_offset(id, z, *instant);
            }
            // 327BB7C → 2B7E08C / 2B7E10C: independent of tile friction and collider material.
            Action::Friction(value) => {
                b.enemy_mut(id).forced.friction =
                    value.map_or(1., |v| bb().number("friction_factor").unwrap_or(v));
            }
            Action::RootHeight(instant) => {
                let Some(tile) = b.root_tile(id) else {
                    return false;
                };
                let z = -b.enemy(id).prefab.height - b.map().tile(tile).locate_height();
                b.set_height_offset(id, z, *instant);
            }
            Action::Volume(value, minus) => {
                let n = bb().int("block_volume").unwrap_or(*value);
                let delta = if *minus { n.wrapping_neg() } else { n };
                b.set_volume_addition(id, b.enemy(id).volume_addition.wrapping_add(delta));
            }
            Action::Preview(from) => {
                let cursor = b.move_cursor(id);
                let route = b.cursor(cursor).route.clone();
                b.spawn_preview(b.current_sid(), route, None, from.then(|| b.grid(id)));
            }
            Action::Nearest { start, independent } => {
                let Some((end, _)) =
                    b.nearest_endpoint(b.grid(id), *start, b.enemy(id).data.motion, true)
                else {
                    return false;
                };
                if *independent {
                    let route = &b.cursor(b.main_cursor(id)).route;
                    let copy = (*b.stage().routes.get(route).data).clone();
                    let fresh = b.generate_route(copy);
                    b.reassign_route(id, fresh, 0);
                }
                b.reconstruct_route(id, end, Vec::new());
            }
            Action::Transport(source, both) => {
                let Some(other) = b
                    .action_target(s, *source)
                    .filter(|&u| b.is_enemy(u) && b.alive(u))
                else {
                    return false;
                };
                if !b.alive(id) {
                    return false;
                }
                let (route, index, pos, face) = b.transport_position(id);
                if *both {
                    let (back, i, p, d) = b.transport_position(other);
                    b.transport(other, (route, index), pos, face);
                    b.transport(id, (back, i), p, d);
                } else {
                    if b.unit(id).disappeared {
                        b.transport(id, (route.clone(), index), pos, face);
                        b.set_disappeared(id, false);
                    }
                    b.transport(other, (route, index), pos, face);
                }
                if b.unit(id).disappeared {
                    b.set_disappeared(id, false);
                }
                if b.unit(other).disappeared {
                    b.set_disappeared(other, false);
                }
            }
            // 325ACF4: release precedes the null tile guard; off-map still disables pulls.
            Action::ForceTile(t) => {
                if b.is_giant_boss(id)
                    || t.immune
                        && b.unit(id)
                            .attributes
                            .flags
                            .immune(crate::engine::Flag::Teleported)
                {
                    return false;
                }
                let Some(mut at) = (match &t.keys {
                    Some((row, col)) => grid(row, col),
                    None => s.tile,
                }) else {
                    return false;
                };
                if t.release {
                    b.release_from_blocker(id);
                    if !b.is_enemy(id) {
                        return false;
                    }
                }
                if b.on_map(at) {
                    let mode = b.enemy(id).motion();
                    if t.nearest && !b.map().passable(at, mode) {
                        let Some(tile) =
                            super::summon::nearest(b, b.tile_point(at), mode.bit(), true)
                        else {
                            return false;
                        };
                        at = tile;
                    }
                    let bound = t
                        .offset_key
                        .as_ref()
                        .and_then(|k| b.board(board).number(k))
                        .unwrap_or(t.offset);
                    let (mut x, mut y) = at.center();
                    if bound > 0. {
                        // 325B0F0: zero goes to the negative side of the excluded square.
                        let (dx, dy) = b.random_imp().vector2((bound, bound));
                        let inner = t.inner.max(0.);
                        let shift = |v: f32| v + if v > 0. { inner } else { -inner };
                        x += shift(dx);
                        y += shift(dy);
                    }
                    // 325B0CC/325B2EC: VisualObject.SetPosition, not ForceSetPositionByWorldCoords.
                    b.set_position(id, (x, y));
                }
                if t.disable_pulls {
                    b.disable_pulls(id);
                }
            }
            // 3301718/33018DC: EnemySkill's timer, not its attached ability's.
            Action::ResetSkill { name, active, wait } => {
                let name = bb().text("skill_name").unwrap_or(name);
                if name.is_empty() {
                    return false;
                }
                let Some(i) = b.find_enemy_skill(id, name, *active) else {
                    return false;
                };
                if let Some(wait) = wait {
                    b.enemy_mut(id).skills[i].timer.reset(*wait);
                } else {
                    b.init_enemy_skill(id, i); // 33018E8
                }
            }
            Action::Skill(t) => {
                let name = bb().text("skill_name").unwrap_or(&t.name);
                if name.is_empty() {
                    return false;
                }
                let Some(i) = b.find_enemy_skill(id, name, t.active) else {
                    return false;
                };
                if t.ready && !b.enemy_skill_available(id, i) {
                    return false;
                }
                let ability = b.enemy(id).skills[i].ability.clone();
                let target = if let Some(sel) = b.ability_selector(&ability).filter(|_| t.find) {
                    b.find_targets(&sel).and_then(|v| v.first().copied())
                } else {
                    b.action_target(s, t.to)
                };
                if target.is_none() && !t.direct {
                    return false;
                }
                if t.clear {
                    b.remove_flagged_buffs(id, crate::engine::Flag::Palsying);
                }
                if let Some(last) = b
                    .last_attack_or_combat(id)
                    .cloned()
                    .filter(|a| t.interrupt || t.unless_expected && a != &ability)
                {
                    b.interrupt_ability(&last);
                }
                return b.trigger_enemy_skill(id, i, target, t.assign);
            }
            Action::Move(row, col, max, key) => {
                let Some(at) = grid(row, col) else {
                    return false;
                };
                let radius = if key.is_empty() {
                    *max
                } else {
                    bb().number(key).unwrap_or(*max)
                };
                let offset = if radius > 0. {
                    let rng = b.random_imp();
                    (
                        rng.range_float(-radius, radius),
                        rng.range_float(-radius, radius),
                    )
                } else {
                    (0., 0.)
                };
                b.move_route_target(id, at, offset);
            }
            Action::Endpoint(keys) => {
                let at = if let Some((row, col)) = keys {
                    let Some(at) = grid(row, col) else {
                        return false;
                    };
                    Some(at)
                } else {
                    None
                };
                b.assign_endpoint(id, at);
            }
            Action::Swap(_, true) => return b.restore_route(id),
            Action::Swap(key, false) => {
                return b
                    .env(key)
                    .and_then(|s| s.query(|m, p| m.route(b, p)))
                    .is_some_and(|route| b.try_swap_route(id, route));
            }
            Action::Remove => {
                let serial = b.enemy(id).options.serial;
                b.routes_mut().runtime.remove(&serial);
            }
            Action::Interrupt => {
                let Some(a) = b.raw_channel(id, Channel::Combat) else {
                    return false;
                };
                b.enemy_mut(id).combat_interrupted = true;
                return b.interrupt_ability(&a);
            }
            Action::Profile(which, on) => b.ask_path_profile(id, *which, *on),
        }
        true
    }
}
