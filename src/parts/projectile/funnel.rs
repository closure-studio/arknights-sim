//! MultiFunnelHitBehaviour: a remote funnel keeps hitting its traced target until it is lost.
use crate::engine::projectile::{ProjectilePart, Scaling};
use crate::engine::{BattleController as Battle, Fp, OptionsData, PeriodicTimer, TargetOptions};
use crate::entity::{AbilityRef, Aim, PartRef, States};
use crate::parts::ability::funnel::remote;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct FunnelHit {
    pub options: Arc<OptionsData>,
}

#[derive(Clone)]
struct Flight {
    timer: PeriodicTimer,
    remaining: Fp,
    options: Option<TargetOptions>,
    talent: Option<AbilityRef>,
}

fn launcher(b: &Battle, me: PartRef) -> Option<(AbilityRef, AbilityRef)> {
    let talent = b.shot_part::<Flight>(me).talent.clone()?;
    let a = b.shot(me.projectile).ability.as_ref()?.lock(b)?;
    Some((talent, a.clone()))
}

// 2EA92CC: subtract another frame only on an invalid target/source, not a regular end.
fn stop(b: &mut Battle, me: PartRef) {
    let dt = b.delta_play_time_fp();
    let own = b.shot_part_mut::<Flight>(me);
    own.remaining = own.timer.remaining - dt;
    own.timer.period = Fp::from(-1);
    own.timer.restart();
    b.stop_shot(me.projectile);
}

impl ProjectilePart for FunnelHit {
    fn init_state(&self, own: &mut States) {
        own.add(Flight {
            timer: PeriodicTimer::new(Fp::from(0)),
            remaining: Fp::from(0),
            options: None,
            talent: None,
        });
    }
    /// 2EA8804
    fn init(&self, b: &mut Battle, me: PartRef, _: &Aim, _: &Aim) {
        let Some(source) = b.shot_source(me.projectile) else {
            return stop(b, me);
        };
        let timer = PeriodicTimer::new(b.unit(source).attack_time() - b.delta_play_time_fp());
        let mut data = OptionsData::clone(&self.options);
        let ability = b
            .shot(me.projectile)
            .ability
            .as_ref()
            .and_then(|own| own.lock(b));
        data.purpose = ability.map_or(0, |a| b.ability(a).purpose);
        let options = b.shot_options(me.projectile, Arc::new(data));
        let talent = remote::talent(b, source);
        let own = b.shot_part_mut::<Flight>(me);
        own.timer = timer;
        own.options = Some(options);
        own.talent = talent;
    }
    /// 2EAEA9C / 2EAF0D4: verify the traced target against the bound options, without a new search.
    fn tick(&self, b: &mut Battle, me: PartRef, dt: Fp) {
        let id = me.projectile;
        let Some(target) = b.shot_target(id).filter(|&t| b.alive(t)) else {
            return stop(b, me);
        };
        let options = &b.shot_part::<Flight>(me).options;
        if !b.shot_source(id).is_some_and(|s| b.alive(s))
            || !options.as_ref().is_some_and(|o| o.verify(b, target))
        {
            return stop(b, me);
        }
        if b.shot(id).reached && b.shot_part_mut::<Flight>(me).timer.update(dt) {
            // 2EA97E4: refresh the hit actions before forcing the hit.
            if let Some((talent, a)) = launcher(b, me) {
                let scale = remote::scale(b, &talent, &a, target);
                b.scale_damage(id, Fp::from_float(scale), Scaling::default());
            }
            b.hit_with(id, target, true);
            b.shot_part_mut::<Flight>(me).timer.restart();
        }
    }
    /// 2EAEC08
    fn stopped(&self, b: &mut Battle, me: PartRef) {
        if b.shot_source(me.projectile).is_none() {
            return;
        }
        if let Some((talent, a)) = launcher(b, me) {
            let remaining = b.shot_part::<Flight>(me).remaining;
            remote::stopped(b, &talent, &a, remaining);
        }
    }
    /// 2EAEDC0
    fn attack_time_changed(&self, b: &mut Battle, me: PartRef, value: Fp) {
        let period = value - b.delta_play_time_fp();
        b.shot_part_mut::<Flight>(me).timer.retime(period);
    }
}
