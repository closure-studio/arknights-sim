//! CastSkillWithLimitTimes keeps the original counter even when another mode supplies the next shot.
use super::*;
use crate::engine::{BattleEvent, BlackboardValue, BuffId};
mod stone;
pub(in crate::parts) use stone::stones;
#[derive(Clone, Default)]
pub(crate) struct Ammunition {
    config: Ammo,
    sources: Vec<(usize, AbilityRef, usize)>,
    changes: Vec<(BuffId, i32, f32)>,
    group: Option<AbilityRef>,
    bursting: bool,
    pub discards: i32,
}
use crate::parts::behaviour::counter::Count;

#[derive(Clone, Copy, Debug, Default)]
struct Ammo {
    finish: bool,
    discard: bool,
    main: bool,
    raw: bool,
    mode: i32,
    extra: bool,
    burst_on_overload: Option<bool>,
}
pub(in crate::parts) fn burst(d: &mut dyn Fields) -> Result<Class> {
    let overload = d.truth("_burstOnOverload")?;
    read(d, Some(overload))
}
pub(in crate::parts) fn ammo(d: &mut dyn Fields) -> Result<Class> {
    read(d, None)
}
fn read(d: &mut dyn Fields, burst_on_overload: Option<bool>) -> Result<Class> {
    Ok(Arc::new(fields(d, burst_on_overload)?))
}
fn fields(d: &mut dyn Fields, burst_on_overload: Option<bool>) -> Result<Ammo> {
    d.ignore(
        Unused::Battle,
        &["_hideProgressOnAffect", "_checkBulletProgressValid"],
    );
    Ok(Ammo {
        burst_on_overload,
        finish: d.truth("_finishSkillWithProgress")?,
        discard: d.truth("_canDiscardRemainingCount")?,
        main: d.truth("_fetchFromMainAttack")?,
        raw: d.truth("_fromMainRawAttack")?,
        mode: d.whole("_modeIndex")?,
        extra: d.truth("_useExtraModeProgress")?,
    })
}
/// GetComponentInChildren of the counters.
pub(in crate::parts) fn counter(b: &Battle, a: &AbilityRef) -> Option<(AbilityRef, usize)> {
    if let Some(i) = b.behaviour_index::<Count>(a) {
        return Some((a.clone(), i));
    }
    b.ability(a)
        .children
        .iter()
        .find_map(|(child, _)| counter(b, child))
}
impl Ammunition {
    // 2A65DCC: currentProgressSource can differ from the original counter.
    fn current(&self, mode: usize) -> Option<(AbilityRef, usize)> {
        let (_, a, i) = self
            .sources
            .iter()
            .find(|(m, _, _)| *m == mode)
            .or_else(|| self.sources.first())?;
        Some((a.clone(), *i))
    }

    /// 2B0B3B8-2B0B478: an affecting ammunition skill whose current counter can recover.
    pub(in crate::parts) fn recoverable(b: &Battle, id: Id) -> bool {
        b.is_character(id)
            && b.has_skill(id)
            && b.skill_affecting(id)
            && b.skill(id)
                .state
                .own
                .find::<Self>()
                .and_then(|ammo| ammo.current(b.unit(id).mode))
                .is_some_and(|(a, i)| b.behaviour::<Count>(&a, i).can_recover())
    }

    // 2A66354 / 2A664F8: both read m_progressSource, never currentProgressSource.
    pub(in crate::parts) fn maximum(&self, b: &Battle, original: bool) -> i32 {
        self.sources.first().map_or(0, |(_, a, i)| {
            let counter = b.behaviour::<Count>(a, *i);
            if original {
                counter.maximum
            } else {
                counter.max_count()
            }
        })
    }

    /// AbilityEventCounter::ManualTriggerCountEvent (31219C4) via CastSkillWithLimitTimes.currentProgressSource.
    pub(crate) fn manual_trigger_count_event(b: &mut Battle, id: crate::engine::InstanceId) {
        let mode = b.unit(id).mode_index();
        let Some((a, i)) = b
            .skill(id)
            .state
            .own
            .find::<Self>()
            .and_then(|ammo| ammo.current(mode))
        else {
            return;
        };
        if !b.affecting(&a) {
            return;
        }
        if let Some(event) = b.behaviour::<Count>(&a, i).event {
            let class = b.ability(&a).behaviours[i].class.clone();
            class.event(b, &a, i, event);
        }
    }

    // 2A66414, 311FD00: only the sum across modes is capped.
    pub(in crate::parts) fn remaining(&self, b: &Battle) -> i32 {
        let Some((_, a, i)) = self.sources.first() else {
            return 0;
        };
        let main = b.behaviour::<Count>(a, *i);
        let max = main.max_count();
        if !self.config.extra {
            return max - main.used;
        }
        let used = self
            .sources
            .iter()
            .map(|(_, a, i)| b.behaviour::<Count>(a, *i).used)
            .sum::<i32>();
        max - used.min(max)
    }

    // 2A684C8 / 3121454: a cast may start before the next tick has found the counter.
    pub(in crate::parts) fn spare(b: &mut Battle, id: Id, probability: Fp) {
        let Some(ammo) = b.skill(id).state.own.find::<Self>() else {
            return;
        };
        let config = ammo.config;
        let skip = b.dice(probability.as_float());
        if b.skill(id).state.own.get::<Self>().sources.is_empty() {
            config.fetch(b, id);
        }
        let current = b.skill(id).state.own.get::<Self>().current(b.unit(id).mode);
        if let Some((a, i)) = current.filter(|(a, _)| b.affecting(a)) {
            b.behaviour_mut::<Count>(&a, i).skip_next = skip;
        }
    }
}
impl Ammo {
    fn burst(&self, b: &mut Battle, id: Id, overload: bool) -> Option<bool> {
        if (overload && !b.skill(id).state.overloaded)
            || !self.progress(b, id).is_some_and(|p| p.above(Fp::from(0)))
        {
            return None;
        }
        let mode = b.unit(id).mode as i32;
        let mut attack = b.skill(id).state.own.get::<Ammunition>().group.clone();
        if attack.is_none()
            && (mode == self.mode || b.skill(id).fields.counter_modes.contains(&mode))
        {
            attack = b
                .channel(id, Channel::Attack)
                .filter(|a| crate::parts::ability::group::has_burst(b, a));
            b.skill_mut(id).state.own.get_mut::<Ammunition>().group = attack.clone();
        }
        if b.attack_trigger(id)
            .is_some_and(|t| b.search_trigger(&t, true))
        {
            let Some(a) = attack.as_ref() else {
                return Some(false);
            };
            // 2A612F4: switching state may itself start the group, so arm the callback first.
            let owner = crate::engine::ObjectPtr::new(b, id);
            let done: crate::entity::Finished = Arc::new(move |b, _, _, _| {
                let Some(id) = owner.lock(b).filter(|&id| b.has_skill(id)) else {
                    return;
                };
                if b.skill(id)
                    .class
                    .progress(b, id)
                    .is_some_and(|p| !p.near(Fp::from(0)))
                {
                    b.skill_mut(id).state.own.get_mut::<Ammunition>().bursting = false;
                }
            });
            if !crate::parts::ability::group::arm_burst(b, a, done) {
                return Some(false);
            }
            if b.character(id).state() == Character::IDLE
                && !b.unit(id).stunned()
                && !b.unit(id).has(Flag::Frozen)
                && b.combat_target(id).is_none()
                && b.search_attack(id)
            {
                b.request_state(id, Character::ATTACK);
            }
            let active = b.character(id).state() == Character::ATTACK;
            b.skill_mut(id).state.own.get_mut::<Ammunition>().bursting = active;
            if active && !b.ability(a).cast.active {
                b.cast_direct(a, None, true);
            }
            // 2A68020: a discard ability returns directly without consuming the remaining bullets.
            return Some(b.skill(id).state.own.get::<Ammunition>().bursting);
        }
        let source = attack
            .as_ref()
            .map(|a| crate::entity::AbilityPtr::new(b, a));
        discard_buffs(b, id, source.as_ref());
        None
    }
    /// DiscardRemainingCountInternal 2A67EA0, with what OnDiscard does.
    fn discard_rest(&self, b: &mut Battle, id: Id, told: impl FnOnce(&mut Battle)) -> bool {
        let limit = b
            .skill(id)
            .board
            .int("ammo_discard_limit_count")
            .unwrap_or(-1);
        let ammo = b.skill_mut(id).state.own.get_mut::<Ammunition>();
        if ammo.sources.is_empty() || limit > 0 && ammo.discards >= limit {
            return false;
        }
        ammo.discards += 1;
        if let Some(result) = self
            .burst_on_overload
            .and_then(|overload| self.burst(b, id, overload))
        {
            return result;
        }
        told(b);
        if !b.alive(id) {
            return true;
        }
        for (_, a, i) in b.skill(id).state.own.get::<Ammunition>().sources.clone() {
            let count = b.behaviour_mut::<Count>(&a, i);
            count.ignore_until_cast = true;
            count.discard(false);
            Count::sync(b, &a, i);
        }
        true
    }
    fn fetch(&self, b: &mut Battle, id: Id) {
        let fields = &b.skill(id).fields;
        let unit = b.unit(id);
        let mode = unit.mode;
        let bullet = self.main
            && (self.mode == mode as i32 || fields.counter_modes.contains(&(mode as i32)));
        // 2A669D8: the explicit progress source can belong to an extra ability.
        let mut source = None;
        if fields.counter {
            source = counter(b, &b.main_skill(id)).or_else(|| {
                b.skill(id)
                    .extra
                    .iter()
                    .find_map(|k| counter(b, &unit.parts[k.0]))
            });
        }
        if bullet {
            let attack = if self.raw {
                b.raw_channel(id, Channel::Attack)
            } else {
                b.channel(id, Channel::Attack)
            };
            if let Some(a) = attack {
                source = counter(b, &a);
            }
        }
        let Some((a, i)) = source else {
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
        b.skill_mut(id).state.own.get_mut::<Ammunition>().sources = sources;
        update_max(b, id);
    }
}
/// `_buffWhenDiscardWithBullet`
fn discard_buffs(b: &mut Battle, id: Id, source: Option<&crate::entity::AbilityPtr>) {
    for data in b.skill(id).discard.clone() {
        let board = b.skill(id).board.clone();
        b.new_buff(id, Some(id), &AbilityBuff { data, board }, source);
    }
}
fn update_max(b: &mut Battle, id: Id) {
    let ammo = b.skill(id).state.own.get::<Ammunition>();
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
    Count::sync(b, &a, i);
}
impl SkillClass for Ammo {
    fn init(&self, b: &mut Battle, id: Id) {
        b.attach_main_skill(id);
        let own = &mut b.skill_mut(id).state.own;
        *own = Default::default();
        own.add(Ammunition {
            config: *self,
            ..Default::default()
        });
        self.fetch(b, id);
    }
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        let ammo = b.skill(id).state.own.find::<Ammunition>()?;
        let (_, a, i) = ammo.sources.first()?;
        let main = b.behaviour::<Count>(a, *i);
        if !self.extra {
            return Some(main.progress());
        }
        let max = main.maximum + main.addition;
        Some(Fp::from(ammo.remaining(b)) / Fp::from(max.max(1)))
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn cast_finish(&self, b: &mut Battle, id: Id, a: &AbilityRef, r: FinishReason, _: bool) {
        b.skill_cast_end(id, a, r);
        // 2A61044: even when the effect continues, unlock only after the base callback.
        if self.burst_on_overload.is_some() {
            b.skill_mut(id).state.own.get_mut::<Ammunition>().bursting = false;
        }
    }
    fn before(&self, b: &mut Battle, id: Id, _: Channel, _: &AbilityRef) -> bool {
        !b.skill(id).state.own.get::<Ammunition>().bursting
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        self.discard
            && !b.skill(id).state.own.get::<Ammunition>().bursting
            && b.skill_affecting(id)
            && self.progress(b, id).is_some()
            && b.unit(id).can_use_ability()
            && !b.unit(id).has(Flag::Levitate)
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if !self.discard || !b.skill_affecting(id) {
            b.skill_mut(id).state.own.get_mut::<Ammunition>().discards = 0;
            return b.begin_skill(id);
        }
        self.discard_rest(b, id, |_| {})
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
        if b.skill(id).state.own.get::<Ammunition>().sources.is_empty() {
            self.fetch(b, id);
        }
        if !self.finish || !self.progress(b, id).is_some_and(|p| p.near(Fp::from(0))) {
            return;
        }
        let sources = b.skill(id).state.own.get::<Ammunition>().sources.clone();
        if self.extra {
            for (_, a, i) in &sources {
                b.behaviour_mut::<Count>(a, *i).discard(true);
                Count::sync(b, a, *i);
            }
        }
        if !sources
            .iter()
            .any(|(_, a, i)| b.behaviour::<Count>(a, *i).ready_to_reset)
        {
            return;
        }
        for (_, a, i) in sources {
            Count::reset_on(b, &a, i);
            Count::sync(b, &a, i);
        }
        let a = b.main_skill(id);
        b.stop_affect(&a);
        b.reset_cooldown(&a, false);
        b.skill_mut(id)
            .state
            .own
            .get_mut::<Ammunition>()
            .sources
            .clear();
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
        if b.skill(id).state.own.find::<Ammunition>().is_none() {
            return false;
        }
        if let (Some((key, base, percent)), Some(uid)) = (&self.maximum, buff) {
            let changes = &mut b.skill_mut(id).state.own.get_mut::<Ammunition>().changes;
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
            // 2A688A0 / 2A68A10: a live magazine keeps its limit until the next fetch.
            if !b.skill_affecting(id) {
                update_max(b, id);
            }
        }
        let ammo = b.skill(id).state.own.get::<Ammunition>();
        let Some((_, main, index)) = ammo.sources.first() else {
            return !self.use_result || self.recover.is_none();
        };
        let max = b.behaviour::<Count>(main, *index);
        let max = max.maximum + max.addition;
        let (a, i) = ammo.current(b.unit(id).mode).unwrap();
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
        let locked = count.ready_to_reset;
        if self.recover.is_some() && !locked {
            Count::sync(b, &a, i);
        }
        let count = b.behaviour_mut::<Count>(&a, i);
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
            Count::sync(b, &a, i);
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
            Count::sync(b, &a, i);
        }
        ok || !self.use_result
    }
}
