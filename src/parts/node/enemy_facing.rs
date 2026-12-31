//! Which way an enemy looks as it goes: m_disableSwitchFaceByMove and m_lastMoveDirVec.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::parse_direction;
use crate::math::EPS;
use crate::read::{Object, Result, Rule::Data};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Act {
    Assign(Option<String>),
    Check { opposite: bool },
    Keep(bool),
}
#[derive(Debug)]
struct Facing(Target, Act);

pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Assign(optional_key(o, "_blackboardKey")?);
    Ok(Box::new(Facing(target(o, "_target")?, act)))
}
pub(in crate::parts) fn check(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let opposite = one_of(
        o,
        "_checkType",
        &[("SAME", false), ("OPPOSITE", true)],
        Data("require SAME or OPPOSITE"),
    )?;
    Ok(Box::new(Facing(
        target(o, "_target")?,
        Act::Check { opposite },
    )))
}
pub(in crate::parts) fn keep(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Keep(o.bool("_disabled")?);
    Ok(Box::new(Facing(target(o, "_targetType")?, act)))
}

impl ActionNode for Facing {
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
        let Some(id) = b.action_target(s, self.0).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let (x, y) = b.enemy(id).last_direction;
        match &self.1 {
            // 33343E4
            Act::Assign(key) => {
                let Some(key) = key else { return false };
                let direction = parse_direction((x, y), 0.);
                b.write(board, key, BlackboardValue::Number(direction.into()));
                true
            }
            // 32DDB54, 2BFF520, 99EA714
            Act::Check { opposite } => {
                let left = b.unit(id).left != *opposite;
                b.enemy(id).keeps_facing && y.abs() <= 0.992 && x.abs() >= EPS && (x <= 0.) == left
            }
            // 3347A80
            Act::Keep(on) => {
                b.enemy_mut(id).keeps_facing = *on;
                true
            }
        }
    }
}
