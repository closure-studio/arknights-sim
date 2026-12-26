//! CastSkillWithLimitTimes keeps the original counter even when another mode supplies the next shot.
use super::*;
use crate::engine::{BattleEvent, BuffId};
use crate::entity::Ammunition;
use crate::parts::behaviour::counter::Count;

#[derive(Debug)]
struct Ammo {
    finish: bool,
    discard: bool,
    main: bool,
    raw: bool,
    mode: i32,
    extra: bool,
}
pub(in crate::parts) fn ammo(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &["_hideProgressOnAffect", "_checkBulletProgressValid"],
    );
    Ok(Arc::new(Ammo {
        finish: d.truth("_finishSkillWithProgress")?,
        discard: d.truth("_canDiscardRemainingCount")?,
        main: d.truth("_fetchFromMainAttack")?,
        raw: d.truth("_fromMainRawAttack")?,
        mode: d.whole("_modeIndex")?,
        extra: d.truth("_useExtraModeProgress")?,
    }))
}

fn counter(b: &Battle, a: &AbilityRef) -> Option<(AbilityRef, usize)> {
    if let Some(i) = b.behaviour_index::<Count>(a) {
        return Some((a.clone(), i));
    }
    b.ability(a)
        .children
        .iter()
        .find_map(|(child, _)| counter(b, child))
}
impl Ammo {
    fn fetch(&self, b: &mut Battle, id: Id) {
        let fields = &b.skill(id).fields;
        let unit = b.unit(id);
        let mode = unit.mode;
        let bullet = self.main
            && (self.mode == mode as i32 || fields.counter_modes.contains(&(mode as i32)));
        let mut main = fields.counter.then(|| b.main_skill(id));
        if bullet {
            let attack = if self.raw {
                b.raw_channel(id, Channel::Attack)
            } else {
                b.channel(id, Channel::Attack)
            };
            main = attack.or(main);
        }
        let Some((a, i)) = main.and_then(|a| counter(b, &a)) else {
            return;
        };
        let mut sources = vec![(mode, a, i)];
        if self.extra && bullet {
            for &m in fields.counter_modes.iter().chain([&self.mode]) {
                let m = m as usize;
                if sources.iter().any(|(own, _, _)| *own == m) {
                    continue;
                }
                if let Some((a, i)) = unit
                    .modes
                    .get(m)
                    .and_then(|v| v.attack.as_ref())
                    .and_then(|a| counter(b, a))
                {
                    sources.push((m, a, i));
                }
            }
        }
        b.skill_mut(id).state.ammo.as_mut().unwrap().sources = sources;
        update_max(b, id);
    }
}
fn update_max(b: &mut Battle, id: Id) {
    let ammo = b.skill(id).state.ammo.as_ref().unwrap();
    let Some((_, a, i)) = ammo.sources.first().cloned() else {
        return;
    };
    let base = b.behaviour::<Count>(&a, i).maximum;
    let (fixed, ratio) = ammo
        .changes
        .iter()
        .fold((0, 0.), |(n, p), (_, x, y)| (n + x, p + y));
    b.behaviour_mut::<Count>(&a, i).addition =
        fixed + Fp::from_float(base as f32 * ratio).round().as_int();
}
impl SkillClass for Ammo {
    fn init(&self, b: &mut Battle, id: Id) {
        b.attach_main_skill(id);
        b.skill_mut(id).state.ammo = Some(Box::<Ammunition>::default());
        self.fetch(b, id);
    }
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        let sources = &b.skill(id).state.ammo.as_ref()?.sources;
        let (_, a, i) = sources.first()?;
        let main = b.behaviour::<Count>(a, *i);
        if !self.extra {
            return Some(main.progress());
        }
        let max = main.maximum + main.addition;
        let used = sources
            .iter()
            .map(|(_, a, i)| b.behaviour::<Count>(a, *i).used)
            .sum::<i32>();
        Some(Fp::from(max - used.min(max)) / Fp::from(max.max(1)))
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        self.discard
            && b.skill_affecting(id)
            && self.progress(b, id).is_some()
            && b.unit(id).can_use_ability()
            && !b.unit(id).has(Flag::Levitate)
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if !self.discard || !b.skill_affecting(id) {
            b.skill_mut(id).state.ammo.as_mut().unwrap().discards = 0;
            return b.begin_skill(id);
        }
        let limit = b
            .skill(id)
            .board
            .int("ammo_discard_limit_count")
            .unwrap_or(-1);
        let ammo = b.skill_mut(id).state.ammo.as_mut().unwrap();
        if ammo.sources.is_empty() || limit > 0 && ammo.discards >= limit {
            return false;
        }
        ammo.discards += 1;
        for (_, a, i) in ammo.sources.clone() {
            let count = b.behaviour_mut::<Count>(&a, i);
            count.ignore_until_cast = true;
            count.discard(false);
        }
        true
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
        if b.skill(id).state.ammo.as_ref().unwrap().sources.is_empty() {
            self.fetch(b, id);
        }
        if !self.finish || !self.progress(b, id).is_some_and(|p| p.near(Fp::from(0))) {
            return;
        }
        let sources = b.skill(id).state.ammo.as_ref().unwrap().sources.clone();
        if self.extra {
            for (_, a, i) in &sources {
                b.behaviour_mut::<Count>(a, *i).discard(true);
            }
        }
        if !sources
            .iter()
            .any(|(_, a, i)| b.behaviour::<Count>(a, *i).ready_to_reset)
        {
            return;
        }
        for (_, a, i) in sources {
            b.behaviour_mut::<Count>(&a, i).reset();
        }
        let a = b.main_skill(id);
        b.stop_affect(&a);
        b.reset_cooldown(&a, false);
        b.skill_mut(id).state.ammo.as_mut().unwrap().sources.clear();
    }
}

/// The four operations of AmmoSkillCountModifier run in field order (32AC308).
#[derive(Debug)]
pub(in crate::parts) struct AmmoChange {
    pub maximum: Option<(Option<String>, i32, bool)>,
    pub recover: Option<(String, i32, bool, bool)>,
    pub consume: Option<(String, i32)>,
    pub discard: Option<(bool, bool)>,
    pub use_result: bool,
}
impl AmmoChange {
    pub(in crate::parts) fn apply(
        &self,
        b: &mut Battle,
        id: Id,
        buff: Option<BuffId>,
        board: &Blackboard,
    ) -> bool {
        if b.skill(id).state.ammo.is_none() {
            return false;
        }
        if let (Some((key, base, percent)), Some(uid)) = (&self.maximum, buff) {
            let changes = &mut b.skill_mut(id).state.ammo.as_mut().unwrap().changes;
            let i = changes.iter().position(|v| v.0 == uid).unwrap_or_else(|| {
                changes.push((uid, 0, 0.));
                changes.len() - 1
            });
            if *percent {
                changes[i].2 = key
                    .as_ref()
                    .map_or(0., |k| board.number(k).unwrap_or(*base as f32));
            } else {
                changes[i].1 = key.as_ref().map_or(0, |k| board.int(k).unwrap_or(*base));
            }
            if b.skill_affecting(id) {
                update_max(b, id);
            }
        }
        let sources = &b.skill(id).state.ammo.as_ref().unwrap().sources;
        let Some((_, main, index)) = sources.first() else {
            return !self.use_result || self.recover.is_none();
        };
        let max = b.behaviour::<Count>(main, *index);
        let max = max.maximum + max.addition;
        let (_, a, i) = sources
            .iter()
            .find(|(mode, _, _)| *mode == b.unit(id).mode)
            .unwrap_or(&sources[0])
            .clone();
        let count = b.behaviour_mut::<Count>(&a, i);
        let ok = self
            .recover
            .as_ref()
            .is_none_or(|(key, base, percent, skip)| {
                let n = if *percent {
                    (board.number(key).unwrap_or(0.) * max as f32).ceil() as i32
                } else {
                    board.int(key).unwrap_or(*base)
                };
                count.recover(n, *skip) > 0
            });
        if let Some((key, base)) = &self.consume {
            let before = count.used;
            let max = count.maximum + count.addition;
            count.used = (count.used + board.int(key).unwrap_or(*base)).min(max);
            let used = count.used - before;
            if used > 0 {
                b.emit(BattleEvent::AmmoConsume, id, Arg::Ammo(used));
            }
            let count = b.behaviour_mut::<Count>(&a, i);
            if count.used == max {
                count.ready_to_reset = true;
            }
        }
        if let Some((soft, notify)) = self.discard {
            if notify {
                let c = b.behaviour::<Count>(&a, i);
                b.emit(
                    BattleEvent::AmmoConsume,
                    id,
                    Arg::Ammo(c.maximum + c.addition - c.used),
                );
            }
            b.behaviour_mut::<Count>(&a, i).discard(soft);
        }
        ok || !self.use_result
    }
}
