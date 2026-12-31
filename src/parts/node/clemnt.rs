use super::{Site, target};
use crate::engine::BattleController;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::math::norm;
use crate::parts::projectile::movement::heading;
use crate::read::{Object, Result};

/// ForceSetToProjectilePosition 325B420: a projectile takes the target along.
#[derive(Debug)]
struct Follow {
    who: Target,
    managed: bool,
    /// `_checkTargetDelayToProjectile`: only one that has fallen behind.
    behind: bool,
}
pub(in crate::parts) fn follow(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Follow {
        who: target(o, "_target")?,
        managed: o.bool("_useSourceManagedProjectile")?,
        behind: o.bool("_checkTargetDelayToProjectile")?,
    }))
}
impl ActionNode for Follow {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let who = b.action_target(s, self.who);
        let Some(id) = who.filter(|&id| b.any_unit(id).is_some()) else {
            return false;
        };
        let Some(shot) = super::a3::shot_of(b, s, self.managed) else {
            return false;
        };
        let [x, y, _] = b.shot(shot).position;
        if self.behind {
            // 325B6E4
            let (dx, dy) = norm(heading(b, shot));
            let [to_x, to_y, _] = b.root_position(id);
            if dx * (to_x - x) + dy * (to_y - y) >= 0. {
                return false;
            }
        }
        b.set_position(id, (x, y));
        true
    }
}
