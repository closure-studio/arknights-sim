use crate::engine::{BattleController, Fp, projectile::ProjectilePart};
use crate::entity::{PartRef, Refusal};
use crate::read::{Log, Rule::Projectiles};
use std::sync::Arc;

/// SourceGraphicFollowBehaviour (cs 1043225): 2EC44FC shows its source in the place of the projectile.
/// 2BD0230 → 2BAF4C4 → 2BD275C moves the mount points along with the graphic; here they stay with the root, so whoever
/// needs one of them during the flight ends the battle.
#[derive(Debug)]
pub(super) struct Carries;
impl Carries {
    fn require_unread(&self, b: &BattleController, me: PartRef) {
        let Some(source) = b.shot_source(me.projectile) else {
            return;
        };
        let own = b.instance_uid(me.projectile);
        let reads = b.shots().into_iter().filter_map(|shot| shot.lock(b));
        let reads = reads.filter(|&shot| shot != me.projectile).any(|shot| {
            b.shot_target(shot) == Some(source)
                || b.shot_source(shot) == Some(source) && b.instance_uid(shot) > own
        });
        if reads {
            let rule = Projectiles("require mount points that follow the projectile");
            let refuse = |log: &Log| {
                Err(log.refuse("projectile".as_ref(), "SourceGraphicFollowBehaviour", rule))
            };
            let error = Log::load::<()>(refuse).unwrap_err();
            b.refuse_mode(source, b.unit(source).mode, Refusal(Arc::new(error)));
        }
    }
}
impl ProjectilePart for Carries {
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        self.require_unread(b, me);
    }
    /// The tick in which its life is over reaches no part.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.require_unread(b, me);
    }
}
