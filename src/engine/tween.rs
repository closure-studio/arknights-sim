use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

use super::{BattleController, Fp, InstanceId};

/// What the battle calls later. It stays in its table meanwhile, so that a clone taken inside has it.
pub(super) type Callback<T> =
    Arc<dyn Fn(&mut BattleController, T) + Send + Sync + UnwindSafe + RefUnwindSafe>;

/// BattleTweenMgr.Tween (cs 276588): a value that goes from `start` to `end` in `duration` seconds.
#[derive(Clone)]
pub struct Tween {
    start: Fp,
    end: Fp,
    duration: Fp,
    delay: Fp,
    ease: Ease,
    on_update: Callback<Fp>,
    on_stop: Option<Callback<()>>,
}

#[derive(Clone, Copy)]
enum Ease {
    Linear,
    OutExpo,
    OutQuad,
}

impl Tween {
    /// BattleTweenMgr.To (0x3A51968), whose callback takes each value.
    pub fn new(
        start: Fp,
        end: Fp,
        duration: Fp,
        on_update: impl Fn(&mut BattleController, Fp)
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) -> Self {
        Self {
            start,
            end,
            duration,
            delay: Fp::from(0),
            ease: Ease::Linear,
            on_update: Arc::new(on_update),
            on_stop: None,
        }
    }

    /// SetEase(easeOutExpo) 2ED59EC/2ED63D8, applied before the FP conversion at 3A52180.
    pub(crate) fn ease_out_expo(mut self) -> Self {
        self.ease = Ease::OutExpo;
        self
    }

    pub(crate) fn ease_out_quad(mut self) -> Self {
        self.ease = Ease::OutQuad;
        self
    }

    /// Tween.SetDelay (0x3A52520).
    pub fn delay(mut self, delay: Fp) -> Self {
        self.delay = delay;
        self
    }

    /// Tween.OnStop (0x3A52570): called once, whether it ends or is stopped.
    pub fn on_stop(
        mut self,
        callback: impl Fn(&mut BattleController) + Send + Sync + UnwindSafe + RefUnwindSafe + 'static,
    ) -> Self {
        self.on_stop = Some(Arc::new(move |battle, ()| callback(battle)));
        self
    }
}

/// One start of a tween, valid in the issuing controller and the clones that inherited it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TweenId(u64);

#[derive(Clone)]
struct Running {
    id: TweenId,
    tween: Tween,
    elapsed: Fp,
    playing: bool,
}

impl Running {
    /// Tween.Tick (0x3A51F58): the value of this step and whether it is the last. `None` during the
    /// delay, whose last step counts in full besides what is left of it (0x3A520AC, 0x3A520EC).
    fn advance(&mut self, dt: Fp) -> Option<(Fp, bool)> {
        let Tween {
            start,
            end,
            duration,
            delay,
            ease,
            ..
        } = &mut self.tween;
        if delay.above(Fp::from(0)) {
            *delay = *delay - dt;
            if *delay >= Fp::from(0) {
                return None;
            }
            self.elapsed = self.elapsed - *delay;
            *delay = Fp::from(0);
        }
        self.elapsed = self.elapsed + dt;
        if self.elapsed >= *duration {
            return Some((*end, true));
        }
        let ratio = self.elapsed / *duration;
        // Tween.Tick 3A5215C–180 converts to float before easing, then back to FP.
        let value = match ease {
            Ease::Linear => *start + (*end - *start) * ratio,
            Ease::OutExpo => {
                let a = start.as_float();
                // Interpolator.easeOutExpo 9960F10.
                Fp::from_float(a + (end.as_float() - a) * (1. - (-10. * ratio.as_float()).exp2()))
            }
            Ease::OutQuad => {
                let (a, t) = (start.as_float(), ratio.as_float());
                // Interpolator.easeOutQuad 9960B64.
                Fp::from_float(a - (end.as_float() - a) * t * (t - 2.))
            }
        };
        Some((value, false))
    }
}

/// BattleTweenMgr.m_tweenList: all tweens of the battle in the order in which they started.
#[derive(Clone, Default)]
pub(crate) struct Tweens {
    last: u64,
    running: Vec<Running>,
}

impl Tweens {
    /// Without the callback of Tween.Play, which [`BattleController::start_tween`] adds.
    fn start(&mut self, tween: Tween) -> TweenId {
        self.last += 1;
        let id = TweenId(self.last);
        self.running.push(Running {
            id,
            tween,
            elapsed: Fp::from(0),
            playing: true,
        });
        id
    }

    /// Tween.Kill(false) (0x3A5244C). Returns what then hears of it: only a tween that plays stops.
    fn stop(&mut self, id: TweenId) -> Option<Callback<()>> {
        let index = self.running.binary_search_by_key(&id.0, |r| r.id.0).ok()?;
        let running = &mut self.running[index];
        if !std::mem::replace(&mut running.playing, false) {
            return None;
        }
        running.tween.on_stop.take()
    }
}

/// The table for the tweens of one unit, for what a unit does by itself.
pub(crate) struct UnitTweens<'a> {
    pub table: &'a mut Tweens,
    pub unit: InstanceId,
}

impl UnitTweens<'_> {
    /// Half a turn of the FaceSwitcher (0x26A8C98, 0x26A9118). The caller has shown its first value.
    pub fn start_half_turn(&mut self, duration: Fp) -> TweenId {
        let unit = self.unit;
        let show = move |battle: &mut BattleController, part: Fp| {
            battle.unit_mut(unit).show_turn(part.as_float());
        };
        let half = Tween::new(Fp::from(0), Fp::from(1), duration, show);
        self.table.start(half.on_stop(move |battle| {
            let (body, mut tweens) = battle.unit_and_tweens(unit);
            let old = body.animation_face();
            body.end_half_turn(&mut tweens);
            battle.sync_animation_face(unit, old);
        }))
    }

    /// HardCoded_InternalSwitchAnimation_BattleTweenVersion.Kill (0x26A8E30) stops its state before
    /// its tween, whose callback then starts no second half (0x26A9050).
    pub fn stop_turn(&mut self, turn: TweenId) {
        self.table.stop(turn);
    }
}

impl BattleController {
    /// BattleController.StartBattleTween (0x26E46B0) and Tween.Play (0x3A5247C), which takes the
    /// first value at once. The first step comes with the next frame, also from a callback.
    pub fn start_tween(&mut self, tween: Tween) -> TweenId {
        let (update, start) = (tween.on_update.clone(), tween.start);
        let id = self.tweens.start(tween);
        update(self, start);
        id
    }

    /// Tween.Kill(false) (0x3A5244C): the value stays where it is.
    pub fn stop_tween(&mut self, id: TweenId) {
        if let Some(on_stop) = self.tweens.stop(id) {
            on_stop(self, ());
        }
    }

    /// BattleTweenMgr.Tick (0x3A51E14).
    pub(super) fn tick_tweens(&mut self, dt: Fp) {
        // Callbacks append and stop tweens. Only the second pass removes any.
        for index in 0..self.tweens.running.len() {
            let running = &mut self.tweens.running[index];
            if !running.playing {
                continue;
            }
            let Some((value, last)) = running.advance(dt) else {
                continue;
            };
            let (id, update) = (running.id, running.tween.on_update.clone());
            update(self, value);
            if last {
                self.stop_tween(id);
            }
        }
        for index in (0..self.tweens.running.len()).rev() {
            if !self.tweens.running[index].playing {
                self.tweens.running.remove(index);
            }
        }
    }
}
