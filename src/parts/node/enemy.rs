use super::{Site, one_of, target};
use crate::engine::{
    BattleController,
    ability::Channel,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::read::{Object, Result, Rule::Data, Unused};
use crate::stage::{GridPosition, map::MotionMode};

type Node = Result<Box<dyn ActionNode>>;
#[derive(Debug)]
struct Command(ActionTargetType, Action);
#[derive(Debug)]
enum Action {
    Move(String, String, f32, String),
    Endpoint(Option<(String, String)>),
    Swap(String, bool),
    Remove,
    Interrupt,
    Profile(u8, bool),
    Motion(Option<i32>),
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
impl ActionNode for Command {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        let bb = b.board(board);
        let grid = |row: &str, col: &str| {
            Some(GridPosition {
                row: bb.int(row)?,
                col: bb.int(col)?,
            })
        };
        match &self.1 {
            Action::Motion(mode) => {
                let mode = match mode.map(|m| bb.int("motion").unwrap_or(m)) {
                    None => None,
                    Some(0) => Some(MotionMode::Walk),
                    Some(1) => Some(MotionMode::Fly),
                    _ => return false,
                };
                b.change_motion(id, mode);
            }
            _ if !b.is_enemy(id) => return false,
            Action::Move(row, col, max, key) => {
                let Some(at) = grid(row, col) else {
                    return false;
                };
                let radius = if key.is_empty() {
                    *max
                } else {
                    bb.number(key).unwrap_or(*max)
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
                    .mode
                    .environment_route(b, key)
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
