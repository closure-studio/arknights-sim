//! BounceHitBehaviour (cs 286995): on each arrival it hits whom it flew to and sends the projectile on to the next.
use super::selector::{Choosing, Selects};
use crate::engine::projectile::Scaling;
use crate::engine::{
    BattleController, BlackboardValue, Checks, CoroutineId, Fp, InstanceId, ObjectPtr, Validator,
};
use crate::entity::{PartRef, States};
use crate::math::{EPS, Vec2};
use crate::parts::ability::hit::merge_scale;
use crate::sort::list_sort;

/// How each bounce changes the scale of the hit.
#[derive(Clone, Debug)]
pub(crate) struct Fading {
    /// `_onlyApplyAppendAtkScaleAfterStartBounceOnce`: after a bounce it is the rate alone.
    pub once: bool,
    /// `_bounceAtkScaleBlackboard`.
    pub key: Option<String>,
    pub overwrite: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct Bounce {
    /// Of the number of targets: `_bounceBBKey` or `times`, and `max_target` for a chain lightning.
    pub key: String,
    /// `_perDamageInterval`, and whether each bounce that is left hits the target once more after it.
    pub interval: f32,
    pub repeats: bool,
    pub rate: f32,
    /// `_baseAtkScaleBlackboard`: native reads `atk_scale`, whatever the field says (2E9B0A4).
    pub from_board: bool,
    pub fading: Option<Fading>,
    /// `_canSelectAllExceptTracetarget`: only the last one is out of the choice.
    pub only_last: bool,
    /// `_allowRepetitionIfNoTarget`, and how many it has to find for it.
    pub again: Option<usize>,
    pub hits_last: bool,
    pub from_last: bool,
    pub check: Option<Validator>,
    pub by_count: bool,
    pub marks: bool,
    pub only_alive: bool,
}
#[derive(Clone, Default)]
struct Bouncing {
    left: i32,
    all: i32,
    interval: f32,
    rate: Fp,
    base: Fp,
    started: bool,
    /// m_targetsList, or m_targetCountDict.
    hit: Vec<(ObjectPtr, u32)>,
    waits: Vec<CoroutineId>,
    checks: Checks,
}
impl Bouncing {
    fn count(&self, target: ObjectPtr) -> u32 {
        let own = self.hit.iter().find(|(ptr, _)| *ptr == target);
        own.map_or(0, |&(_, count)| count)
    }
}
impl Bounce {
    /// 2E9B284.
    fn deal(&self, b: &mut BattleController, own: &Selects, me: PartRef, target: InstanceId) {
        if !self.only_alive || b.alive(target) {
            own.deal(b, me, target, false);
        }
    }
    /// _ApplyAtkScale 2E9C188.
    fn fade(&self, b: &mut BattleController, me: PartRef) {
        let Some(fading) = &self.fading else {
            return;
        };
        let own = b.shot_part::<Bouncing>(me);
        let done = own.all - own.left;
        let scale = match own.started {
            false => own.base,
            true if fading.once && done > 0 => own.rate,
            true => (0..done).fold(own.base, |scale, _| merge_scale(scale, own.rate)),
        };
        if let Some(key) = &fading.key {
            let board = b.shot(me.projectile).payload.board.clone();
            b.write(Some(&board), key, BlackboardValue::Number(scale.as_float()));
        }
        let how = Scaling {
            overwrite: fading.overwrite,
            ..Default::default()
        };
        b.scale_damage(me.projectile, scale, how);
    }
    fn mark(&self, b: &mut BattleController, me: PartRef, bounced: bool) {
        if self.marks {
            let board = b.shot(me.projectile).payload.board.clone();
            let value = BlackboardValue::Number(f32::from(u8::from(bounced)));
            b.write(Some(&board), "first_bounce_flag", value);
        }
    }
    /// 2E9BB60-BE24: whom it flies to next.
    fn next(
        &self,
        b: &mut BattleController,
        own: &Selects,
        me: PartRef,
        at: Vec2,
    ) -> Option<InstanceId> {
        let found = b.find_targets_at(&Selects::selector(b, me), at, None);
        let found = found.unwrap_or_default();
        let last = b.shot_target(me.projectile);
        let state = b.shot_part::<Bouncing>(me);
        let counted = found
            .iter()
            .map(|&id| (state.count(ObjectPtr::new(b, id)), id));
        let mut counted: Vec<_> = counted.collect();
        if self.by_count {
            list_sort(&mut counted, |a, b| a.0.cmp(&b.0));
            if counted.len() > 1 {
                counted.retain(|&(_, id)| Some(id) != last);
            }
            return counted.first().map(|&(_, id)| id);
        }
        if let Some(&(_, id)) = counted.iter().find(|&&(count, _)| count == 0) {
            return Some(id);
        }
        if self.again.is_some_and(|least| found.len() >= least) {
            return found.into_iter().find(|&id| Some(id) != last);
        }
        if let Some(last) = last.filter(|_| self.hits_last) {
            self.deal(b, own, me, last);
        }
        None
    }
    /// _DoEndBounce 2E9C3E8, _StopProjectile 2E9C4B4.
    fn end(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        b.bounce_to(id, None);
        if super::movement::returns_after_bounce(b, id) {
            return;
        }
        let own = b.shot_part::<Bouncing>(me);
        let wait = own.interval * own.all as f32;
        if wait <= EPS {
            b.stop_shot(id);
            return;
        }
        b.shot_after(id, wait, move |b, id| {
            for wait in std::mem::take(&mut b.shot_part_mut::<Bouncing>(me).waits) {
                b.stop_battle_coroutine(wait);
            }
            b.stop_shot(id);
        });
    }
}
impl Choosing for Bounce {
    fn state(&self, own: &mut States) {
        own.add(Bouncing::default());
    }
    /// 2E9AB94.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &crate::entity::Aim) {
        self.mark(b, me, false);
        let board = b.shot(me.projectile).payload.board.clone();
        let entries = b.board(Some(&board));
        let all = (entries.int(&self.key).unwrap_or(0) - 1).max(0);
        let interval = entries.number("chain.interval").unwrap_or(self.interval);
        let base = match self.from_board {
            true => b.fp(Some(&board), "atk_scale", 1.),
            false => Fp::from(1),
        };
        let mut checks = Checks::new();
        if let Some(check) = &self.check {
            check.set_data(entries, &mut checks);
        }
        *b.shot_part_mut(me) = Bouncing {
            checks,
            left: all,
            all,
            interval,
            rate: b.fp(Some(&board), "chain.atk_scale", self.rate),
            base,
            ..Bouncing::default()
        };
    }
    /// 2E9B3A0.
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        let id = me.projectile;
        let at = match b.shot_target(id) {
            Some(target) => {
                let [x, y, _] = b.root_position(target);
                (x, y)
            }
            None => b.shot(id).trace_at.filter(|_| self.from_last).unwrap_or(at),
        };
        if let Some(target) = b.shot_target(id) {
            let Bouncing { left, interval, .. } = *b.shot_part::<Bouncing>(me);
            for time in (1..=left).filter(|_| self.repeats) {
                let (kind, own, target) = (self.clone(), own.clone(), ObjectPtr::new(b, target));
                let wait = b.shot_after(id, interval * time as f32, move |b, _| {
                    if let Some(target) = target.lock(b) {
                        kind.deal(b, &own, me, target);
                    }
                });
                b.shot_part_mut::<Bouncing>(me).waits.push(wait);
            }
            self.fade(b, me);
            self.deal(b, own, me, target);
        }
        let last = b.shot_target(id);
        let ptr = last.map(|last| ObjectPtr::new(b, last));
        let state = b.shot_part_mut::<Bouncing>(me);
        if self.only_last && !self.by_count {
            state.hit.clear();
        }
        if let Some(ptr) = ptr {
            match state.hit.iter_mut().find(|(own, _)| *own == ptr) {
                Some((_, count)) => *count += 1,
                None => state.hit.push((ptr, 1)),
            }
        }
        let goes_on = state.left > 0;
        let holds = self.check.as_ref().is_none_or(|check| {
            let mut checks = std::mem::take(&mut b.shot_part_mut::<Bouncing>(me).checks);
            let own = (check, &mut checks);
            let holds = last.is_some_and(|last| b.shot_validates(id, own, last, false));
            b.shot_part_mut::<Bouncing>(me).checks = checks;
            holds
        });
        let goes_on = holds && goes_on;
        let next = match goes_on {
            true => self.next(b, own, me, at),
            false => None,
        };
        if next.is_none() {
            self.end(b, me);
            return;
        }
        b.bounce_to(id, next);
        let state = b.shot_part_mut::<Bouncing>(me);
        state.left -= 1;
        state.started = true;
        self.mark(b, me, true);
    }
}
