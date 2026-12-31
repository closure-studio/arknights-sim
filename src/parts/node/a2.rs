use super::{Site, target};
use crate::engine::{
    BattleController, BlackboardValue, Flag, Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Check {
    Overflow(String),
    Minus,
    Resist,
    Sandbox,
    Legion,
}
#[derive(Debug)]
struct OnUnit(Target, Check);

pub(in crate::parts) fn overflow(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(
        target(n, "_target")?,
        Check::Overflow(n.string("_blackboardKey")?.into()),
    )))
}
pub(in crate::parts) fn minus(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_targetType")?, Check::Minus)))
}
pub(in crate::parts) fn resist(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_targetType")?, Check::Resist)))
}
pub(in crate::parts) fn sandbox(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.bool("_enabled")?;
    Ok(Box::new(OnUnit(target(n, "_target")?, Check::Sandbox)))
}
pub(in crate::parts) fn legion(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.bool("_needKeepStatus")?;
    Ok(Box::new(OnUnit(target(n, "_sourceType")?, Check::Legion)))
}
impl ActionNode for OnUnit {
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
        match &self.1 {
            // 3198CD4
            Check::Overflow(key) => {
                if s.modifier.is_cancelled() || board.is_none() {
                    return false;
                }
                let excess = (s.modifier.value() - b.unit(id).hp).max(Fp::default());
                b.write(board, key, BlackboardValue::Number(excess.as_float()));
                true
            }
            // 3330A34
            Check::Minus => b.unit(id).minus_hp.above(Fp::default()),
            // 32D0768 / 2755B44 / 274BC0C: COLD, not ATTRACTED as in automatic resistance.
            Check::Resist => {
                let buffs = &b.unit(id).buffs;
                let mask =
                    Flag::Stunned.bit() | Flag::Frozen.bit() | Flag::Cold.bit() | Flag::Doze.bit();
                buffs.listed().any(|uid| buffs.masks(uid).flags & mask != 0)
            }
            // 3293FF0 / 2B6EBE0: the SANDBOX click bit is UI-only.
            Check::Sandbox => b.is_character(id),
            // 326BCA8: none of the supported game modes is LegionGameMode.
            Check::Legion => false,
        }
    }
}
