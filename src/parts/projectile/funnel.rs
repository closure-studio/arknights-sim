//! A remote funnel keeps hitting its traced target until it is lost.
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, ProjectilePart, Scaling};
use crate::engine::{
    Arg, BattleController as Battle, Fp, OptionsData, PeriodicTimer, TargetOptions, UnitEvent,
};
use crate::entity::{AbilityRef, Aim, PartRef, ProjectileData, ProjectileEvent, States};
use crate::parts::ability::funnel::{self, remote};
use crate::parts::node::condition::stays_still;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct FunnelHit {
    pub options: Arc<OptionsData>,
    /// `_waitFirstPeriod` of FunnelHitbehaviour; MultiFunnelHitBehaviour uses its own clock.
    pub single: Option<bool>,
    /// Whitw2S1HitBehaviour stays only on an enemy that stands still.
    pub still: bool,
    pub burst: Option<Burst>,
}

#[derive(Debug)]
pub(crate) struct Burst {
    pub start: usize,
    pub shots: Vec<Arc<ProjectileData>>,
    pub actions: ActionList,
}

#[derive(Clone)]
struct Flight {
    timer: PeriodicTimer,
    remaining: Fp,
    options: Option<TargetOptions>,
    talent: Option<AbilityRef>,
    index: usize,
    prob: f32,
    limit: i32,
}

#[test]
fn funnel_prd_is_shared_across_flights_of_one_ability() {
    use crate::engine::{BlackboardValue, edited_neighbours};
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_gdglow_funnel_s1_1")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "prob", BlackboardValue::Number(0.00002));
    b.write(Some(&board), "max_stack_cnt", BlackboardValue::Number(2.));
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let (index, (_, part)) = data
        .parts
        .iter()
        .enumerate()
        .find(|(_, (name, _))| *name == "GdglowHitBehaviour")
        .unwrap();
    for explodes in [false, true] {
        let projectile = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed([1., 1., 0.]),
                target: b.hit_mount(target),
            })
            .unwrap();
        b.shot_mut(projectile).reached = true;
        part.tick(&mut b, PartRef { projectile, index }, Fp::from(5));
        assert_eq!(b.shot(projectile).stopped, explodes);
        assert_eq!(
            b.shots()
                .into_iter()
                .filter_map(|p| p.lock(&b))
                .any(|id| b.shot(id).data.key.as_ref() == "projectile_chr_gdglow_funnel_s12_3"),
            explodes
        );
    }
}

fn launcher(b: &Battle, me: PartRef) -> Option<(AbilityRef, AbilityRef)> {
    let talent = b.shot_part::<Flight>(me).talent.clone()?;
    let a = b.shot(me.projectile).ability.as_ref()?.lock(b)?;
    Some((talent, a.clone()))
}

// 2EA92CC: subtract another frame on loss or explosion, not a regular end.
fn stop(b: &mut Battle, me: PartRef, multi: bool) {
    let dt = b.delta_play_time_fp();
    let own = b.shot_part_mut::<Flight>(me);
    if multi {
        own.remaining = own.timer.remaining - dt;
    }
    own.timer.period = Fp::from(-1);
    own.timer.restart();
    b.stop_shot(me.projectile);
}

// 2EA8C28: test before updating the trait's streak.
fn roll(b: &mut Battle, me: PartRef) -> bool {
    let own = b.shot_part::<Flight>(me);
    let (prob, limit) = (own.prob, own.limit);
    if prob <= crate::math::EPS {
        return false;
    }
    let Some(a) = b
        .shot(me.projectile)
        .ability
        .as_ref()
        .and_then(|a| a.lock(b))
        .cloned()
    else {
        return false;
    };
    let key = b.ability_prd_key(&a);
    b.dice_prd(key, prob, limit)
}

impl ProjectilePart for FunnelHit {
    fn init_state(&self, own: &mut States) {
        own.add(Flight {
            timer: PeriodicTimer::new(Fp::from(0)),
            remaining: Fp::from(0),
            options: None,
            talent: None,
            index: 0,
            prob: 0.,
            limit: 0,
        });
    }
    /// 2EA7910 / 2EA8804
    fn init(&self, b: &mut Battle, me: PartRef, _: &Aim, _: &Aim) {
        let Some(source) = b.shot_source(me.projectile) else {
            return stop(b, me, self.single.is_none());
        };
        let time = b.unit(source).attack_time();
        let (timer, talent) = if let Some(wait) = self.single {
            let mut timer = PeriodicTimer::new(time.max(Fp::from(0)));
            timer.reset(wait);
            (timer, funnel::cammou(b, source))
        } else {
            (
                PeriodicTimer::new(time - b.delta_play_time_fp()),
                remote::talent(b, source),
            )
        };
        let mut data = OptionsData::clone(&self.options);
        let ability = b
            .shot(me.projectile)
            .ability
            .as_ref()
            .and_then(|own| own.lock(b));
        data.purpose = ability.map_or(0, |a| b.ability(a).purpose);
        let options = b.shot_options(me.projectile, Arc::new(data));
        // 2EA8490: snapshot the board once per flight, including on reuse.
        if let Some(burst) = &self.burst {
            let board = b.board(Some(&b.shot(me.projectile).payload.board));
            let prob = board.number("prob").unwrap_or_default();
            let limit = board.int("max_stack_cnt").unwrap_or_default();
            let own = b.shot_part_mut::<Flight>(me);
            own.index = burst.start;
            own.prob = prob;
            own.limit = limit;
        }
        let own = b.shot_part_mut::<Flight>(me);
        own.timer = timer;
        own.options = Some(options);
        own.talent = talent;
    }
    /// 2EA7CD8 / 2EA7E10, 2EAEA9C / 2EAF0D4 and 2ECE5F4: verify the trace without searching again.
    fn tick(&self, b: &mut Battle, me: PartRef, dt: Fp) {
        let id = me.projectile;
        let options = &b.shot_part::<Flight>(me).options;
        let valid = b
            .shot_target(id)
            .is_some_and(|t| b.alive(t) && options.as_ref().is_some_and(|o| o.verify(b, t)));
        let moves = |t| b.is_enemy(t) && !stays_still(b, t);
        let valid = valid && !(self.still && b.shot_target(id).is_some_and(moves));
        if !valid || !b.shot_source(id).is_some_and(|s| b.alive(s)) {
            stop(b, me, self.single.is_none());
            // 2EA7D74 falls through to hasReached, even after Stop.
            if self.single.is_none() {
                return;
            }
        }
        if b.shot(id).reached && b.shot_part_mut::<Flight>(me).timer.update(dt) {
            // 2EA8044 / 2EA97E4: refresh hit actions before forcing the hit.
            if let Some(target) = b.shot_target(id) {
                if let Some(burst) = self.burst.as_ref().filter(|_| roll(b, me)) {
                    // 2EA86C8 ANDs the hook result into an initially false flag (2EA95E8).
                    let index = b.shot_part::<Flight>(me).index;
                    if let Some(child) = b.launch(Launch {
                        data: &burst.shots[index],
                        from: Origin::Projectile(id),
                        start: Aim::None,
                        target: b.hit_mount(target),
                    }) {
                        b.register_actions(
                            child,
                            ProjectileEvent::HitObject,
                            &burst.actions,
                            false,
                            false,
                        );
                    }
                    b.shot_part_mut::<Flight>(me).timer.restart();
                    return stop(b, me, true);
                }
                let scale = if self.single.is_some() {
                    let talent = b.shot_part::<Flight>(me).talent.clone();
                    talent.map(|a| funnel::single_scale(b, &a, Some(target)))
                } else {
                    launcher(b, me).map(|(talent, a)| remote::scale(b, &talent, &a, target))
                };
                if let Some(scale) = scale {
                    b.scale_damage(id, Fp::from_float(scale), Scaling::default());
                }
                b.hit_with(id, target, true);
            }
            b.shot_part_mut::<Flight>(me).timer.restart();
        }
    }
    // 2EA9430: only a surviving target advances the next explosion.
    fn hit(&self, b: &mut Battle, me: PartRef, target: crate::engine::InstanceId) {
        if let Some(burst) = self.burst.as_ref().filter(|_| b.alive(target)) {
            let own = b.shot_part_mut::<Flight>(me);
            own.index = (own.index + 1) % burst.shots.len();
        }
    }
    /// 2EA821C / 2EAEC08
    fn stopped(&self, b: &mut Battle, me: PartRef) {
        let Some(source) = b.shot_source(me.projectile) else {
            return;
        };
        if self.single.is_some() {
            b.emit(UnitEvent::AttackCheckpoint, source, Arg::Nothing);
        } else if let Some((talent, a)) = launcher(b, me) {
            let remaining = b.shot_part::<Flight>(me).remaining;
            remote::stopped(b, &talent, &a, remaining);
        }
    }
    /// 2EA8324 / 2EAEDC0
    fn attack_time_changed(&self, b: &mut Battle, me: PartRef, value: Fp) {
        let period = if self.single.is_some() {
            value
        } else {
            value - b.delta_play_time_fp()
        };
        b.shot_part_mut::<Flight>(me).timer.retime(period);
    }
}
