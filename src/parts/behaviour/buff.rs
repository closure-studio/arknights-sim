//! Buff behaviours share the ability board but not their armed flags or grant IDs.
use crate::engine::ability::{BehaviourClass, BuffList};
use crate::engine::{BattleController, BuffId, Fp, InstanceId, ObjectPtr, Sort};
use crate::entity::{AbilityEvent, AbilityRef, Attachment, BuffData, FinishReason, PartState};
use std::sync::Arc;

fn grant(b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) {
    if let Some(owner) = b.ability(a).owner.lock(b) {
        for data in buffs.iter() {
            b.give_ability_buff(a, owner, data);
        }
    }
}
#[derive(Debug)]
pub(crate) struct AfterAffecting {
    pub buffs: BuffList,
    pub stop_only: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Armed(pub bool);
impl BehaviourClass for AfterAffecting {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Armed::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Armed>(a, i).0 = false;
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::CastStart {
            b.behaviour_mut::<Armed>(a, i).0 = true;
        }
    }
    /// 3118B08: not OnCastFinish. An active buff can affect its owner long after that.
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        if self.stop_only || !b.behaviour::<Armed>(a, i).0 || b.affecting(a) {
            return;
        }
        b.behaviour_mut::<Armed>(a, i).0 = false;
        grant(b, a, &self.buffs);
    }
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        if self.stop_only {
            grant(b, a, &self.buffs);
        }
    }
}
/// GlazeTalentAbilityTrigger
#[derive(Debug)]
pub(crate) struct FarHit {
    /// `_mask`.
    pub families: u32,
    pub buff: Arc<BuffData>,
}
impl BehaviourClass for FarHit {
    /// 3117DF0
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        let owner = b.ability_owner(a);
        if event == AbilityEvent::Detached {
            b.unit_mut(owner).unregister_attachment(a, Some(i));
        } else if event == AbilityEvent::Attached {
            let data = self.buff.clone();
            let extra = Attachment {
                by: a.clone(),
                behaviour: Some(i),
                families: self.families,
                apply: Arc::new(move |b, by, target, source, attack, _| {
                    // 3116ECC, 31171AC: the talent checks its own range; the attack grants the buff.
                    let selector = b.ability_selector(by);
                    let near = selector.is_some_and(|own| b.selector_holds(&own, target));
                    let board = b.ability(by).board.clone();
                    let share = b.board(Some(&board)).number("buff_prob").unwrap_or(0.);
                    if !near && share > 0. && b.dice(share) {
                        b.new_buff_from_boards(target, source, &data, &board, None, attack);
                    }
                }),
            };
            b.unit_mut(owner).register_attachment(extra);
        }
    }
}
#[derive(Debug)]
pub(crate) enum Condition {
    Always,
    Fewer { maximum: i32, load: bool },
    Absent,
}
#[derive(Debug)]
pub(crate) struct BuffToOwner {
    pub buffs: BuffList,
    pub event: AbilityEvent,
    pub once: bool,
    pub condition: Condition,
    pub when: AbilityEvent,
}
#[derive(Clone, Default)]
struct Triggered {
    ran: bool,
    passed: bool,
    maximum: i32,
}
impl BehaviourClass for BuffToOwner {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Triggered::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if let Condition::Fewer { maximum, load } = self.condition {
            let board = b.board(Some(&b.ability(a).board));
            b.behaviour_mut::<Triggered>(a, i).maximum = if load {
                board.int("max_target").unwrap_or(maximum)
            } else {
                maximum
            };
        }
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Triggered>(a, i).ran = false;
    }
    /// 311A6DC: sample the condition at its own event and consume it even on a suppressed repeat.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == self.when {
            let passed = match self.condition {
                Condition::Always => true,
                Condition::Fewer { .. } => {
                    let n = b
                        .ability(a)
                        .cast
                        .targets
                        .iter()
                        .filter(|p| p.lock(b).is_some_and(|id| b.alive(id)))
                        .count();
                    (n as i32) < b.behaviour::<Triggered>(a, i).maximum
                }
                Condition::Absent => !self.buffs.iter().any(|data| {
                    b.enabled_buffs(b.ability_owner(a), &data.key, crate::engine::By::Anyone)
                        .next()
                        .is_some()
                }),
            };
            b.behaviour_mut::<Triggered>(a, i).passed = passed;
        }
        if event != self.event {
            return;
        }
        let state = b.behaviour_mut::<Triggered>(a, i);
        if !matches!(self.condition, Condition::Always) && !std::mem::take(&mut state.passed) {
            return;
        }
        if self.once && state.ran {
            return;
        }
        grant(b, a, &self.buffs);
        b.behaviour_mut::<Triggered>(a, i).ran = true;
    }
}
#[derive(Debug)]
pub(crate) struct During {
    pub buffs: BuffList,
    pub start: AbilityEvent,
    pub end: AbilityEvent,
    pub force: bool,
}
#[derive(Clone, Default)]
struct Owned {
    added: bool,
    buffs: Vec<BuffId>,
}
/// Each is known as soon as it is there: what its start sets off can already take it back.
fn give_owned(b: &mut BattleController, a: &AbilityRef, i: usize, buffs: &BuffList) {
    if let Some(id) = b.ability(a).owner.lock(b) {
        for data in buffs.iter() {
            if let Some(buff) = b.give_ability_buff(a, id, data) {
                b.behaviour_mut::<Owned>(a, i).buffs.push(buff);
            }
        }
    }
}
fn take_owned(b: &mut BattleController, a: &AbilityRef, i: usize) {
    for buff in std::mem::take(b.behaviour_mut::<Owned>(a, i)).buffs {
        b.remove_buff(buff);
    }
}
/// 311D13C: one UID list per behaviour, independent of casts and the ability's own passives.
#[derive(Debug)]
pub(crate) struct ExtraPassive(pub BuffList);
impl BehaviourClass for ExtraPassive {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Owned::default())
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        match event {
            AbilityEvent::Attached => give_owned(b, a, i, &self.0),
            AbilityEvent::Detached if b.ability(a).owner.lock(b).is_some() => take_owned(b, a, i),
            _ => {}
        }
    }
}
/// ChargeTimeListener: buffs of the owner while the reserve of the ability passes the comparison.
#[derive(Debug)]
pub(in crate::parts) struct ChargeTimes {
    pub compare: crate::parts::target::Comparison,
    pub key: String,
    pub least: i32,
    pub buffs: BuffList,
}
#[derive(Clone, Default)]
struct Reached {
    /// m_chargeTime.
    least: i32,
    /// m_reachTreshold, which a detach leaves as it is.
    now: bool,
    buffs: Vec<BuffId>,
}
impl ChargeTimes {
    /// 311CA98
    fn clear(b: &mut BattleController, a: &AbilityRef, i: usize) {
        if b.ability(a).owner.lock(b).is_some() {
            for buff in std::mem::take(&mut b.behaviour_mut::<Reached>(a, i).buffs) {
                b.remove_buff(buff);
            }
        }
    }
}
impl BehaviourClass for ChargeTimes {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Reached::default())
    }
    /// 311C4C4
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let board = b.board(Some(&b.ability(a).board));
        let least = board.int(&self.key).unwrap_or(self.least);
        b.behaviour_mut::<Reached>(a, i).least = least;
    }
    /// 311C6C4, 311C77C: an ability without a reserve never passes.
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        let least = Fp::from(b.behaviour::<Reached>(a, i).least);
        let now = crate::parts::ability::charge::charge_times(b, a, false)
            .is_some_and(|times| self.compare.test(Fp::from(times), least));
        if std::mem::replace(&mut b.behaviour_mut::<Reached>(a, i).now, now) == now {
            return;
        }
        if !now {
            return Self::clear(b, a, i);
        }
        // 311CBA8
        let owner = b.ability(a).owner.lock(b);
        if let Some(id) = owner.filter(|_| b.behaviour::<Reached>(a, i).buffs.is_empty()) {
            for data in self.buffs.iter() {
                if let Some(buff) = b.give_ability_buff(a, id, data) {
                    b.behaviour_mut::<Reached>(a, i).buffs.push(buff);
                }
            }
        }
    }
    /// 311C9F4
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            Self::clear(b, a, i);
        }
    }
}
impl BehaviourClass for During {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Owned::default())
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == self.start && !b.behaviour::<Owned>(a, i).added {
            give_owned(b, a, i, &self.buffs);
            // 311B134: an unsuccessful grant still consumes this start.
            b.behaviour_mut::<Owned>(a, i).added = true;
        }
        if event == self.end
            || event == AbilityEvent::Detached
            || self.force && event == AbilityEvent::CastEnd
        {
            take_owned(b, a, i);
        }
    }
}
/// BuffDuringCasting (3118ED4, 31190AC) and BuffDuringCastingFixed (31191F4, 3119448). A cast that starts anew
/// replaces those of the last one.
#[derive(Debug)]
pub(crate) struct WhileCasting {
    pub buffs: BuffList,
    /// 31195F8: whether a detach ends them too, which can discard a cast without finishing it.
    pub detach: bool,
}
impl BehaviourClass for WhileCasting {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Owned::default())
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        take_owned(b, a, i);
        give_owned(b, a, i, &self.buffs);
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        take_owned(b, a, i);
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if self.detach && event == AbilityEvent::Detached {
            take_owned(b, a, i);
        }
    }
}
/// BuffWhenCastOnSameTarget. Neither new data nor a detach makes it forget the last target.
#[derive(Debug)]
pub(crate) struct SameTarget {
    pub same: BuffList,
    pub switched: BuffList,
}
#[derive(Clone, Default)]
struct LastTarget(Option<ObjectPtr>);
impl BehaviourClass for SameTarget {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(LastTarget::default())
    }
    /// 311B2A8. It logs an error for more than one target, and two casts without any are at the same.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        let targets = &b.ability(a).cast.targets;
        if event != AbilityEvent::SpellOn || targets.len() > 1 {
            return;
        }
        let now = targets.first().copied();
        let last = std::mem::replace(&mut b.behaviour_mut::<LastTarget>(a, i).0, now);
        let buffs = if last == now {
            &self.same
        } else {
            &self.switched
        };
        grant(b, a, buffs);
    }
}
/// BuffToCastTargets
#[derive(Debug)]
pub(crate) struct ToCastTargets {
    pub buffs: BuffList,
    /// `_maxNum` and `_limitTargetNum`.
    pub limit: Option<i32>,
    pub sort: &'static Sort,
    /// `_extraCondition` VALID_CAST_TARGETS_EQUAL_TO_ONE.
    pub lone: bool,
    /// `_clearBuffWhenChangeTarget`, and `_alsoClearBuffWhenCastInterrupted` with it.
    pub moves: Option<bool>,
}
#[derive(Clone, Default)]
struct Chosen {
    most: usize,
    targets: Vec<InstanceId>,
    last: Option<ObjectPtr>,
    buffs: Vec<BuffId>,
}
impl ToCastTargets {
    /// 3119D6C
    fn clear(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let own = b.behaviour_mut::<Chosen>(a, i);
        let (last, buffs) = (own.last.take(), std::mem::take(&mut own.buffs));
        if last.is_some_and(|last| last.lock(b).is_some_and(|id| b.alive(id))) {
            for buff in buffs {
                b.remove_buff(buff);
            }
        }
    }
}
impl BehaviourClass for ToCastTargets {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Chosen::default())
    }
    /// 311997C
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let board = b.board(Some(&b.ability(a).board));
        let most = self.limit.map_or(128, |limit| {
            board.int("max_target").unwrap_or(limit).max(0) as usize
        });
        b.behaviour_mut::<Chosen>(a, i).most = most;
    }
    /// 3119A54
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached && self.moves.is_some() {
            Self::clear(b, a, i);
        }
        if event != AbilityEvent::SpellOn {
            return;
        }
        let targets = b.ability(a).cast.targets.iter();
        let targets = targets.filter_map(|target| target.lock(b));
        let mut targets: Vec<_> = targets.filter(|&id| b.alive(id)).collect();
        let most = b.behaviour::<Chosen>(a, i).most;
        let reference = b.reference(b.ability_owner(a));
        b.rank(&mut targets, self.sort, &reference, most);
        if self.lone && targets.len() > 1 {
            targets.clear();
        }
        b.behaviour_mut::<Chosen>(a, i).targets = targets;
    }
    /// 3119EA4: a further cast on the same target gives it the buffs once more.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        target: Option<InstanceId>,
    ) {
        let own = b.behaviour::<Chosen>(a, i);
        let Some(target) = target.filter(|id| own.targets.contains(id)) else {
            return;
        };
        if self.moves.is_some() && own.last.and_then(|last| last.lock(b)) != Some(target) {
            Self::clear(b, a, i);
            let last = Some(ObjectPtr::new(b, target));
            b.behaviour_mut::<Chosen>(a, i).last = last;
        }
        for data in self.buffs.iter() {
            let given = b.give_ability_buff(a, target, data);
            if let Some(buff) = given.filter(|_| self.moves.is_some()) {
                b.behaviour_mut::<Chosen>(a, i).buffs.push(buff);
            }
        }
    }
    /// 311A218
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, why: FinishReason) {
        if self.moves == Some(true) && why != FinishReason::Normal {
            Self::clear(b, a, i);
        }
    }
}
/// CachedBuffToCastTargetsBehaviour
#[derive(Debug)]
pub(crate) struct Cached {
    pub event: AbilityEvent,
    pub buffs: BuffList,
    /// `_maxCacheTime`; None with `_notCacheTime`.
    pub time: Option<f32>,
}
#[derive(Clone, Default)]
struct Kept {
    targets: Vec<(ObjectPtr, Vec<BuffId>)>,
    timing: bool,
    elapsed: Fp,
}
impl Cached {
    /// 311BFD4: the buffs of a target that is gone went with it.
    fn take(b: &mut BattleController, (target, buffs): (ObjectPtr, Vec<BuffId>)) {
        if target.lock(b).is_some() {
            for buff in buffs {
                b.remove_buff(buff);
            }
        }
    }
    /// 311BDBC
    fn clear(b: &mut BattleController, a: &AbilityRef, i: usize) {
        for kept in std::mem::take(&mut b.behaviour_mut::<Kept>(a, i).targets) {
            Self::take(b, kept);
        }
    }
    /// 311B818
    fn update(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let state = b.behaviour_mut::<Kept>(a, i);
        (state.timing, state.elapsed) = (self.time.is_some(), Fp::default());
        let targets = b.ability(a).cast.targets.iter().copied();
        let current: Vec<_> = targets
            .filter(|target| target.lock(b).is_some_and(|id| b.alive(id)))
            .collect();
        for at in (0..b.behaviour::<Kept>(a, i).targets.len()).rev() {
            let target = b.behaviour::<Kept>(a, i).targets[at].0;
            if target.lock(b).is_none() || !current.contains(&target) {
                let kept = b.behaviour_mut::<Kept>(a, i).targets.remove(at);
                Self::take(b, kept);
            }
        }
        for target in current {
            // 311BC18: what an earlier target set off can have killed this one.
            let Some(id) = target.lock(b).filter(|&id| b.alive(id)) else {
                continue;
            };
            let known = &b.behaviour::<Kept>(a, i).targets;
            if known.iter().any(|(kept, _)| *kept == target) {
                continue;
            }
            // 311C10C
            let mut given = Vec::new();
            for data in self.buffs.iter() {
                given.extend(b.give_ability_buff(a, id, data));
            }
            let state = b.behaviour_mut::<Kept>(a, i);
            state.targets.push((target, given));
        }
    }
}
impl BehaviourClass for Cached {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Kept::default())
    }
    /// 311BD14
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == self.event {
            self.update(b, a, i);
        }
        if event == AbilityEvent::Detached {
            Self::clear(b, a, i);
        }
    }
    /// 311BEDC
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        let state = b.behaviour_mut::<Kept>(a, i);
        let Some(time) = self.time.filter(|_| state.timing) else {
            return;
        };
        state.elapsed = state.elapsed + dt;
        if state.elapsed >= Fp::from_float(time) {
            Self::clear(b, a, i);
            b.behaviour_mut::<Kept>(a, i).timing = false;
        }
    }
}
