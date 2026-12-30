//! CacheAtkToBBBehaviour snapshots the ability owner's ATK before detaching its board.
use crate::engine::projectile::ProjectilePart;
use crate::engine::{BattleController, BlackboardValue, Fp, PeriodicTimer};
use crate::entity::{Aim, PartRef, States};

#[derive(Debug)]
pub(super) struct CacheAtk {
    pub increase: Option<Growth>,
    pub after_reach: bool,
    pub offset: f32,
}
#[derive(Debug)]
pub(super) struct Growth {
    pub interval: (String, f32),
    pub value: (String, f32),
    pub max: (String, f32),
}
#[derive(Clone)]
struct Cached {
    original: Fp,
    reached: bool,
    timer: PeriodicTimer,
    value: Fp,
    max: Fp,
}
impl ProjectilePart for CacheAtk {
    fn init_state(&self, own: &mut States) {
        own.add(Cached {
            original: Fp::from(0),
            reached: false,
            timer: PeriodicTimer::new(Fp::from(0)),
            value: Fp::from(0),
            max: Fp::from(0),
        });
    }
    /// 29D6828, 29E3490, 29E6EFC
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let shot = b.shot(me.projectile);
        let Some(a) = shot.ability.as_ref().and_then(|a| a.lock(b)) else {
            return;
        };
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return;
        };
        let board = shot.payload.board.clone();
        let atk = b.unit(owner).atk();
        let original = b.fp(Some(&board), "atk_scale", 1.);
        let read = |(key, default): &(String, f32)| b.fp(Some(&board), key, *default);
        let growth = self
            .increase
            .as_ref()
            .map(|g| (read(&g.interval), read(&g.value), read(&g.max)));
        let state = b.shot_part_mut::<Cached>(me);
        state.original = original;
        state.reached = false;
        if let Some((interval, value, max)) = growth {
            state.timer = PeriodicTimer::new(interval);
            state.value = value;
            state.max = max;
        }
        if !self.after_reach {
            state.timer.remaining = Fp::from_float(self.offset).min(state.timer.period);
        }
        b.write(
            Some(&board),
            "cached_atk",
            BlackboardValue::Number(atk.as_float()),
        );
        b.register_board(me.projectile, &board, false);
    }
    /// 29D6BFC, 3E6EF18
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        let state = b.shot_part_mut::<Cached>(me);
        state.reached = true;
        if self.after_reach {
            state.timer.remaining = Fp::from_float(self.offset).min(state.timer.period);
        }
    }
    /// 29D6D94, 3E6F118: Update(true) includes the epsilon.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let state = b.shot_part_mut::<Cached>(me);
        if self.increase.is_none() || self.after_reach && !state.reached {
            return;
        }
        state.timer.update(dt);
        if !state.timer.ready() {
            return;
        }
        state.timer.restart();
        let (step, max) = (state.value, state.max);
        let board = b.shot(me.projectile).payload.board.clone();
        let value = (b.fp(Some(&board), "atk_scale", 0.) + step).min(max);
        b.write(
            Some(&board),
            "atk_scale",
            BlackboardValue::Number(value.as_float()),
        );
    }
    /// 29D6CE4
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        let original = b.shot_part::<Cached>(me).original;
        let board = b.shot(me.projectile).payload.board.clone();
        b.write(
            Some(&board),
            "atk_scale",
            BlackboardValue::Number(original.as_float()),
        );
    }
}
