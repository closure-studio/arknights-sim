//! What asks or tells Act44SideBattleManager.
use super::{ALL, ActionNode, B, BoardRef, Node, NodeRef, Number, Snapshot, SourceType, Target};
use crate::parts::node::{Site, one_of, target};
use crate::read::{Object, Rule::Data, Unused};

#[derive(Debug)]
struct Rush {
    env: String,
    act: Act,
}
#[derive(Debug)]
enum Act {
    /// Act44SideIsInRushTime 316A52C
    Active,
    /// Act44SideEndRushTimeByBoss 316A2CC
    End,
    /// Act44SideAssignRushTimeProgressToBlackboard 316AF8C
    Assign(Target, String),
    /// YmgpckTouchTargetGainScoreOrGrade 3169C78 with `_effectTime`
    Touch(Target, f32),
}
fn read(o: &mut Object<'_>, act: Act) -> Node {
    let env = o.string("_envSysKey")?.into();
    Ok(Box::new(Rush { env, act }))
}
pub(in crate::parts) fn active(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(o, Act::Active)
}
pub(in crate::parts) fn end(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(o, Act::End)
}
pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = o.string("_blackboardKey")?.into();
    let of = target(o, "_targetType")?;
    read(o, Act::Assign(of, key))
}
pub(in crate::parts) fn touch(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // TouchWithEntityGainGrade 2890B54 reads a dictionary that nothing fills: 288E6D4 has no caller.
    one_of(
        o,
        "_gainType",
        &[("SCORE", ())],
        Data("require a gain of score"),
    )?;
    o.ignore(Unused::Native, &["_hitCountKey"]);
    let of = target(o, "_targetType")?;
    let time = o.float("_effectTime")?;
    read(o, Act::Touch(of, time))
}
impl ActionNode for Rush {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match &self.act {
            Act::Active => b.in_rush(&self.env) == Some(true),
            Act::End => b.end_rush(&self.env),
            Act::Assign(of, key) => {
                let Some(left) = b.rush_left(&self.env) else {
                    return false;
                };
                let unit = b.action_target(s, *of).is_some();
                let known = unit && board.is_some() && !key.is_empty();
                if known {
                    b.write(board, key, Number(left));
                }
                known
            }
            Act::Touch(of, time) => {
                let of = b.action_target(s, *of);
                of.is_some_and(|id| b.touch_for_score(&self.env, id, *time))
            }
        }
    }
}
