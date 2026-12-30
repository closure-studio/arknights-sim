//! CoolDownAfterHitBehaviour: a single clock gates contacts for the whole projectile.
use super::*;
use crate::engine::{Checks, Validator};

#[derive(Debug)]
pub(crate) struct Cooldown {
    pub period: Fp,
    pub options: Arc<OptionsData>,
    pub validator: Option<Validator>,
    pub shapes: Vec<Shape>,
    pub camouflage: bool,
}
#[derive(Clone, Default)]
struct Clock {
    period: Fp,
    elapsed: Fp,
    ready: bool,
    options: Option<TargetOptions>,
    checks: Checks,
}
impl ProjectilePart for Cooldown {
    fn init_state(&self, own: &mut States) {
        own.add(Clock {
            period: self.period,
            ..Clock::default()
        });
    }
    // 2EA2C00: Init reopens the gate; only the ready transition zeros elapsed time.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let period = board.number("cooldown").map(Fp::from_float);
        let mut checks = Checks::new();
        if let Some(v) = &self.validator {
            v.set_data(board, &mut checks);
        }
        let options = b.shot_options(me.projectile, self.options.clone());
        let clock = b.shot_part_mut::<Clock>(me);
        clock.options = Some(options);
        clock.checks = checks;
        clock.ready = true;
        if let Some(period) = period {
            clock.period = period;
        }
        b.watch_part(me, None);
    }
    // 2EA28CC: compare before adding this tick, without the movement's scale.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let clock = b.shot_part_mut::<Clock>(me);
        if !clock.ready {
            if clock.elapsed.at_most(clock.period) {
                clock.elapsed = clock.elapsed + dt;
            } else {
                clock.ready = true;
                clock.elapsed = Fp::from(0);
            }
        }
    }
    fn colliders(&self, _: &BattleController, _: PartRef) -> Vec<Shape> {
        self.shapes.clone()
    }
    // 2EA2ECC / 2EA3124 / 2EA3324: Exit is never gated.
    fn touch(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let clock = b.shot_part::<Clock>(me);
        let (id, weight) = match what {
            Touch::Exit(id) => (id, 2000),
            _ if !clock.ready => return,
            Touch::Border => return b.stop_at_border(me),
            Touch::Enter(id) => (id, 1000),
            Touch::Stay(id) => (id, 0),
        };
        if b.unit(id)
            .in_layer_mask(clock.options.as_ref().unwrap().side_mask)
        {
            b.queue_touch(me, what, id, weight);
        }
    }
    fn touched(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let id = me.projectile;
        let target = match what {
            Touch::Exit(target) => return b.hit_target_left(id, target),
            Touch::Enter(target) | Touch::Stay(target) => target,
            Touch::Border => return,
        };
        let clock = b.shot_part::<Clock>(me);
        if !b.alive(target) || !clock.options.as_ref().unwrap().verify_any_side(b, target) {
            return;
        }
        if let Some(v) = &self.validator {
            let mut checks = std::mem::take(&mut b.shot_part_mut::<Clock>(me).checks);
            let valid = b.shot_validates(id, (v, &mut checks), target, false);
            b.shot_part_mut::<Clock>(me).checks = checks;
            if !valid {
                return;
            }
        }
        // 2EA3834: repeat the gate for queued contacts. Even a rejected duplicate starts the wait.
        if b.shot_part::<Clock>(me).ready && (self.camouflage || !b.is_camouflaged(target)) {
            b.hit_with(id, target, false);
            b.shot_part_mut::<Clock>(me).ready = false;
        }
    }
}
