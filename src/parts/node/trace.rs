//! The nodes that steer what an enemy traces, and that choose where it goes instead. All allow ALL sources.
use super::enemy::location;
use super::{Site, one_of, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::ability::trace::{self, Switch};
use crate::read::{Object, Result, Rule::Data};
use crate::sort::legacy_sort;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    /// AssignSpecificPositionAmongPositionListToBlackboard (Execute 3336D08).
    Position {
        list: String,
        key: String,
        farthest: bool,
        reachable: bool,
    },
    /// SandboxEnableTraceTarget (Execute 3293CF4).
    Enable(Switch, bool),
    /// SandboxMarkTraceReached (Execute 3294244).
    Reached,
    /// SandboxSetEnemyTraceTarget (Execute 3298FCC).
    Lead { to: Target, force: bool },
}
#[derive(Debug)]
struct OnEnemy(Target, Action);

pub(in crate::parts) fn position(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let farthest = one_of(
        o,
        "_filterType",
        &[("NEAREST_TO_TARGET", false), ("FARTHEST_TO_TARGET", true)],
        Data("require NEAREST_TO_TARGET or FARTHEST_TO_TARGET"),
    )?;
    let action = Action::Position {
        list: o.string("_positionListKey")?.into(),
        key: o.string("_blackboardKey")?.into(),
        farthest,
        reachable: o.bool("_checkReachable")?,
    };
    Ok(Box::new(OnEnemy(target(o, "_targetType")?, action)))
}
pub(in crate::parts) fn enable(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // 3293E74: the tile comes before the whole.
    let (tile, whole) = (o.bool("_traceTileInstead")?, o.bool("_wholeTraceInstead")?);
    let what = match (tile, whole) {
        (true, _) => Switch::Tiles,
        (false, true) => Switch::Whole,
        (false, false) => Switch::Targets,
    };
    let action = Action::Enable(what, o.bool("_enabled")?);
    Ok(Box::new(OnEnemy(target(o, "_target")?, action)))
}
pub(in crate::parts) fn reached(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnEnemy(target(o, "_target")?, Action::Reached)))
}
pub(in crate::parts) fn lead(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let action = Action::Lead {
        to: target(o, "_targetType")?,
        force: o.bool("_force")?,
    };
    Ok(Box::new(OnEnemy(target(o, "_sourceType")?, action)))
}

impl ActionNode for OnEnemy {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        if let Action::Position {
            list,
            key,
            farthest,
            reachable,
        } = &self.1
        {
            if list.is_empty() || key.is_empty() {
                return false;
            }
            // _GetPositionList 3336F38: one bad entry spoils the list.
            let text = b.board(board).text(list).unwrap_or_default();
            let Some(mut found) = text.split('|').map(location).collect::<Option<Vec<_>>>() else {
                return false;
            };
            // _FilterPositionList 3337158, comparator 33376B4.
            let at = b.grid(id);
            legacy_sort(&mut found, |a, c| {
                let [a, c] = [a, c].map(|p| (p.row - at.row).abs() + (p.col - at.col).abs());
                a.cmp(&c)
            });
            if *reachable {
                let route = b.cursor(b.main_cursor(id)).route.clone();
                found.retain(|&p| b.route_leads(&route, p));
            }
            let Some(p) = (if *farthest {
                found.last()
            } else {
                found.first()
            }) else {
                return false;
            };
            b.write(board, key, Value::String(format!("({},{})", p.row, p.col)));
            return true;
        }
        let Some(a) = b.enemy(id).tracer.clone() else {
            return false;
        };
        match &self.1 {
            Action::Position { .. } => unreachable!("handled above"),
            Action::Enable(what, on) => trace::enable(b, &a, *what, *on),
            Action::Reached => trace::mark_reached(b, &a),
            Action::Lead { to, force } => {
                let to = b.action_target(s, *to);
                let Some(to) = to.filter(|&to| b.any_unit(to).is_some()) else {
                    return false;
                };
                if !*force && trace::has_target(b, &a) {
                    return true;
                }
                // 3299240: everybody who stands on the root tile of the target, in the order of its slots.
                let there = match b.root_tile(to) {
                    Some(at) => b.occupants(at).collect(),
                    None => vec![to],
                };
                return there
                    .into_iter()
                    .any(|to| b.cast_on(&a, Some(to), None, true));
            }
        }
        true
    }
}
