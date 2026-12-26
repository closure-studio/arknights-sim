//! AuraHitBehaviour (cs 222285): whoever is within its colliders and passes its check is hit once, and is let go
//! when it leaves them.
use super::hit::Around;
use crate::engine::projectile::{ProjectilePart, Scaling, Touch};
use crate::engine::{
    BattleController, Checks, Fp, InstanceId, ObjectPtr, OptionsData, RangeRef, Shape,
    TargetOptions, Validator,
};
use crate::entity::{Aim, PartRef, States};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct AuraHit {
    pub options: Arc<OptionsData>,
    pub check: Option<Validator>,
    pub around: Around,
    /// `_onlyCheckHitWhenReachTarget`: its colliders are off before.
    pub on_reach: bool,
    /// `_hitTargetNoDamage`.
    pub harmless: bool,
    /// How many ticks lie between two checks of those whom it has refused: `_tickInterval`, or 10.
    pub ticks: u32,
}
#[derive(Clone, Default)]
struct Waiting {
    range: Option<RangeRef>,
    options: Option<TargetOptions>,
    /// m_collisionHandlerInited.
    watches: bool,
    ticks: u32,
    /// m_invalidTarget: they are within and not taken.
    refused: Vec<ObjectPtr>,
    checks: Checks,
}
impl AuraHit {
    fn options(b: &BattleController, me: PartRef) -> &TargetOptions {
        let own = &b.shot_part::<Waiting>(me).options;
        own.as_ref().expect("Init has bound it")
    }
    fn watch(b: &mut BattleController, me: PartRef) {
        b.shot_part_mut::<Waiting>(me).watches = true;
        b.watch_part(me);
    }
    /// _DoTargetCheckAndEnter 2E980E4: false for one that it does not take now.
    fn enter(&self, b: &mut BattleController, me: PartRef, target: InstanceId) -> bool {
        let id = me.projectile;
        let takes = b.alive(target)
            && Self::options(b, me).verify_any_side(b, target)
            && self.check.as_ref().is_none_or(|check| {
                // 2E99F7C: it asks for no side.
                let mut checks = std::mem::take(&mut b.shot_part_mut::<Waiting>(me).checks);
                let takes = b.shot_validates(id, (check, &mut checks), target, true);
                b.shot_part_mut::<Waiting>(me).checks = checks;
                takes
            });
        if !takes {
            return false;
        }
        if self.harmless {
            let how = Scaling {
                overwrite: false,
                once: false,
            };
            b.scale_damage(id, Fp::from(0), how);
        }
        b.hit_with(id, target, false);
        true
    }
}
impl ProjectilePart for AuraHit {
    fn init_state(&self, own: &mut States) {
        own.add(Waiting::default());
    }
    /// 2E99DBC.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let options = b.shot_options(me.projectile, self.options.clone());
        let range = b.shot_part::<Waiting>(me).range.clone();
        let range = self.around.reset(b, me, range, false);
        let mut checks = Checks::new();
        if let Some(check) = &self.check {
            let board = b.board(Some(&b.shot(me.projectile).payload.board));
            check.set_data(board, &mut checks);
        }
        *b.shot_part_mut(me) = Waiting {
            checks,
            range,
            options: Some(options),
            ..Waiting::default()
        };
        if !self.on_reach {
            Self::watch(b, me);
        }
    }
    /// 2E98E04 and _UpdateInvalidTarget 30725BC, which walks backwards.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let mut checks = std::mem::take(&mut b.shot_part_mut::<Waiting>(me).checks);
        b.tick_checks(&mut checks, dt);
        b.shot_part_mut::<Waiting>(me).checks = checks;
        if !b.shot_part::<Waiting>(me).watches {
            if !b.shot(me.projectile).reached {
                return;
            }
            Self::watch(b, me);
        }
        let own = b.shot_part_mut::<Waiting>(me);
        own.ticks += 1;
        if own.ticks < self.ticks {
            return;
        }
        own.ticks = 0;
        for ptr in own.refused.clone().into_iter().rev() {
            if ptr.lock(b).is_none_or(|id| self.enter(b, me, id)) {
                let own = b.shot_part_mut::<Waiting>(me);
                own.refused.retain(|other| *other != ptr);
            }
        }
    }
    /// 2E994DC: nobody leaves it after its end.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        b.shot_part_mut::<Waiting>(me).refused.clear();
    }
    fn colliders(&self, b: &BattleController, me: PartRef) -> Vec<Shape> {
        self.around
            .shapes(b, b.shot_part::<Waiting>(me).range.as_ref())
    }
    /// 2E98898, 2E98B80. The handler calls back at once.
    fn touch(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let (Touch::Enter(id) | Touch::Exit(id)) = what else {
            if what == Touch::Border {
                b.stop_shot(me.projectile);
            }
            return;
        };
        if !Self::options(b, me).admits(b.unit(id).side) {
            return;
        }
        let ptr = ObjectPtr::new(b, id);
        if what == Touch::Enter(id) {
            if !self.enter(b, me, id) {
                b.shot_part_mut::<Waiting>(me).refused.push(ptr);
            }
        } else if !b.shot(me.projectile).stopped {
            b.shot_part_mut::<Waiting>(me)
                .refused
                .retain(|own| *own != ptr);
            b.hit_target_left(me.projectile, id);
        }
    }
}
