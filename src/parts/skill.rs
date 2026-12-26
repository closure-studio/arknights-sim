//! Overrides of BasicSkill and its behaviours. The state machine and callbacks live on the owner.
use crate::engine::{
    Arg, BattleController as Battle, Blackboard, BuffEvent, Flag, Fp, InstanceId as Id, UnitEvent,
    ability::Channel,
};
use crate::entity::{
    AbilityBuff, AbilityRef, Character, FinishReason, Registrant, Replaced, SkillBehaviour,
    SkillClass, SkillEvent,
};
use crate::parts::behaviour::counter::Count;
use crate::read::{Fields, Result, Rule::Skills, Unused};
use crate::stage::SkillType;
use std::sync::Arc;

type Class = Arc<dyn SkillClass>;
type Behaviour = Arc<dyn SkillBehaviour>;
pub(crate) type Reader = fn(&mut dyn Fields) -> Result<Class>;
pub(crate) type BehaviourReader = fn(&mut dyn Fields) -> Result<Behaviour>;

fn auto(b: &mut Battle, id: Id) {
    if b.skill(id).kind == SkillType::Auto {
        b.automatic_skill(id);
    }
}
#[derive(Debug)]
struct Cast;
pub(super) fn cast(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Cast))
}
/// CastTokenSkill.UpdateSpRecovery 2A694C0 queries the card, not the deployed units.
#[derive(Debug)]
struct CastToken(bool);
pub(super) fn token(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(CastToken(d.truth("_stopSpWhenTokenIsFull")?)))
}
impl SkillClass for CastToken {
    fn stop_for_stock(&self, b: &Battle, id: Id) -> bool {
        self.0
            && b.find_card(b.unit(id).player_side, b.character_data(id).linked)
                .is_some_and(|c| b.card(c).stock == b.card(c).max_stack)
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        Cast.available(b, id)
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        Cast.tick(b, id, dt);
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        Cast.do_cast(b, id, state)
    }
}
impl SkillClass for Cast {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
}

/// The ordinary and fixed classes differ only in the two tick decisions, 2A70DBC/2A70E90.
#[derive(Debug)]
struct Next {
    cancel: bool,
    pre: Option<bool>,
}
pub(super) fn replace(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Next {
        cancel: d.truth("_cancelIfSearchTargetFailed")?,
        pre: None,
    }))
}
pub(super) fn fixed(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Next {
        cancel: d.truth("_cancelIfSearchTargetFailed")?,
        pre: Some(d.truth("_allowReplacementOnTick")?),
    }))
}
impl Next {
    fn register(&self, b: &mut Battle, id: Id) {
        let a = b.main_skill(id);
        let original = b
            .channel(id, Channel::Attack)
            .or_else(|| b.channel(id, Channel::Combat));
        let trigger = b.skill_trigger(id);
        b.register_replacement(
            id,
            Replaced {
                by: Registrant::Skill,
                ability: a.clone(),
                trigger,
                cancel_on_miss: self.cancel,
            },
        );
        if let Some(old) = original {
            let cooldown = b.ability(&old).cooldown;
            b.ability_mut(&a).cooldown = cooldown;
        } else {
            b.ability_mut(&a).cooldown.make_ready();
        }
    }
}
fn ordinary_before(b: &mut Battle, id: Id) {
    if b.skill(id).kind != SkillType::Auto || !b.skill_available(id) {
        return;
    }
    if b.skill_trigger(id)
        .is_some_and(|t| !b.search_trigger(&t, true))
    {
        return;
    }
    b.cast_skill(id, false);
    b.reset_cooldown(&b.main_skill(id), false);
}
impl SkillClass for Next {
    fn next_attack(&self) -> bool {
        true
    }
    fn init(&self, _: &mut Battle, _: Id) {}
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_skill(id, false)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, _: bool) -> bool {
        if b.has_replacement(id, Registrant::Skill) || !b.pay(id) {
            return false;
        }
        self.register(b, id);
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if b.skill(id).kind != SkillType::Auto
            || self.pre == Some(false)
            || b.ability(&b.main_skill(id)).cast.active
        {
            return;
        }
        let Some(t) = b.skill_trigger(id) else { return };
        if !b.search_trigger(&t, false)
            || !b.skill_available(id)
            || b.has_replacement(id, Registrant::Skill)
        {
            return;
        }
        if self.pre.is_none() {
            b.cast_skill(id, false);
            return;
        }
        if [Channel::Attack, Channel::Combat]
            .into_iter()
            .any(|c| b.casting_channel(id, c))
        {
            return;
        }
        self.register(b, id);
        b.skill_mut(id).state.pre_registered = true;
    }
    fn before(&self, b: &mut Battle, id: Id, _: Channel, a: &AbilityRef) -> bool {
        let own = b.main_skill(id);
        if std::mem::take(&mut b.skill_mut(id).state.pre_registered)
            && b.has_replacement(id, Registrant::Skill)
            && a == &own
        {
            if b.skill_available(id) {
                if b.pay(id) {
                    b.cast_succeeds(id);
                    return true;
                }
                b.skill_event(id, SkillEvent::Failed);
            }
            b.cancel_replacement(id, Registrant::Skill);
            return false;
        }
        if a != &own {
            ordinary_before(b, id);
        }
        true
    }
    fn after(&self, b: &mut Battle, id: Id, _: Channel, a: &AbilityRef, _: FinishReason) {
        let own = b.main_skill(id);
        if a == &own && b.cancel_replacement(id, Registrant::Skill) {
            b.update_recovery(id);
        }
        b.reset_cooldown(&own, false);
    }
    fn finish(&self, b: &mut Battle, id: Id) {
        b.cancel_replacement(id, Registrant::Skill);
    }
}

#[derive(Debug)]
struct Addition;
pub(super) fn addition(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Addition))
}
impl SkillClass for Addition {
    fn next_attack(&self) -> bool {
        true
    }
    fn init(&self, _: &mut Battle, _: Id) {}
    fn before(&self, b: &mut Battle, id: Id, _: Channel, _: &AbilityRef) -> bool {
        if !b.ability(&b.main_skill(id)).attached {
            ordinary_before(b, id);
        }
        true
    }
    fn do_cast(&self, b: &mut Battle, id: Id, _: bool) -> bool {
        if !b.pay(id) {
            return false;
        }
        b.attach_main_skill(id);
        true
    }
    fn after(&self, b: &mut Battle, id: Id, _: Channel, _: &AbilityRef, _: FinishReason) {
        b.detach_ability(&b.main_skill(id));
        b.update_recovery(id);
    }
}

#[derive(Debug)]
struct Passive;
pub(super) fn passive(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Passive))
}
impl SkillClass for Passive {
    fn available(&self, _: &mut Battle, _: Id) -> bool {
        false
    }
    fn do_cast(&self, _: &mut Battle, _: Id, _: bool) -> bool {
        false
    }
}
#[derive(Debug)]
struct AutoPassive;
pub(super) fn auto_passive(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(AutoPassive))
}
impl SkillClass for AutoPassive {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !b.used_up(id) && b.ready(&b.main_skill(id)) && b.enough(id) && b.skill_owner_ready(id)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if b.skill(id).kind == SkillType::Passive {
            b.automatic_skill(id);
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
}
#[derive(Debug)]
struct Appear {
    locate: bool,
    multiple: bool,
}
pub(super) fn appear(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Appear {
        locate: d.truth("_castOnLocate")?,
        multiple: false,
    }))
}
pub(super) fn multi_appear(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Appear {
        locate: d.truth("_castOnLocate")?,
        multiple: true,
    }))
}
impl SkillClass for Appear {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        let s = &b.skill(id).state;
        !s.appeared || self.multiple && s.pending_appear
    }
    fn born(&self, b: &mut Battle, id: Id) {
        if !self.locate {
            b.begin_skill(id);
        }
        b.skill_mut(id).state.pending_appear = false;
    }
    fn locate(&self, b: &mut Battle, id: Id) {
        if self.locate {
            b.begin_skill(id);
        }
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        if self.multiple && b.skill(id).state.pending_appear && b.skill_owner_ready(id) {
            b.stop_affect(&b.main_skill(id));
            b.skill_end(id);
            if b.begin_skill(id) {
                b.skill_mut(id).state.pending_appear = false;
            }
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        let ok = b.cast_direct(&b.main_skill(id), b.skill_once(id, state), false);
        if ok {
            b.skill_mut(id).state.appeared = true;
        }
        ok
    }
}

#[derive(Debug)]
struct Attach {
    infinite: bool,
}
pub(super) fn attach(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Attach {
        infinite: d.truth("_isInfinity")?,
    }))
}
impl Attach {
    fn end(&self, b: &mut Battle, id: Id) {
        if !b.skill(id).state.attached {
            return;
        }
        b.detach_ability(&b.main_skill(id));
        b.skill_mut(id).state.attached = false;
        b.skill_mut(id).state.remaining = Fp::from(0);
        b.update_recovery(id);
        b.skill_end(id);
    }
}
impl SkillClass for Attach {
    fn init(&self, _: &mut Battle, _: Id) {}
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !b.skill(id).state.attached && !b.used_up(id) && b.basic_available(id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        if !b.pay(id) {
            return false;
        }
        b.attach_main_skill(id);
        let time = b.skill(id).board.number("duration").unwrap_or(-1.);
        b.skill_mut(id).state.remaining = Fp::from_float(time);
        b.skill_mut(id).state.attached = true;
        b.skill_start(id);
        if let Some(once) = b.skill_once(id, state) {
            once(b, &b.main_skill(id), FinishReason::Normal, false);
        }
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        if !self.infinite && b.skill(id).state.attached {
            let left = b.skill(id).state.remaining - dt;
            b.skill_mut(id).state.remaining = left;
            if left <= Fp::from(0) {
                self.end(b, id);
            }
        }
    }
    fn finish(&self, b: &mut Battle, id: Id) {
        self.end(b, id);
    }
}

#[derive(Debug)]
struct Toggle {
    mode: usize,
    down: Option<usize>,
    restart: bool,
    handled: bool,
}
pub(super) fn toggle(d: &mut dyn Fields) -> Result<Class> {
    let mode = d.whole("_switchToMode")? as usize;
    let down = d
        .truth("_switchToModeDown")?
        .then_some(d.whole("_downMode")? as usize);
    d.ignore(Unused::Battle, &["_skipAudioWhenToggleInternal"]);
    Ok(Arc::new(Toggle {
        mode,
        down,
        restart: d.truth("_restartFSM")?,
        handled: d.truth("_useAbilityHandleToggle")?,
    }))
}
impl SkillClass for Toggle {
    fn init(&self, _: &mut Battle, _: Id) {}
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        !b.used_up(id) && b.basic_available(id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        if !b.pay(id) {
            return false;
        }
        let a = b.main_skill(id);
        let on = !b.skill(id).state.attached;
        if !self.handled {
            let mode = if !on {
                b.unit(id).default_mode
            } else if b.skill_faces_down(id) {
                self.down.unwrap_or(self.mode)
            } else {
                self.mode
            };
            b.switch_ability_mode(id, mode, false, self.restart, false);
        }
        b.skill_mut(id).state.attached = on;
        if on {
            b.attach_main_skill(id);
        } else {
            b.detach_ability(&a);
        }
        b.notify_ability(&a, BuffEvent::ToggleSkillStart);
        b.emit(UnitEvent::ToggleSkill, id, Arg::On(on));
        if let Some(once) = b.skill_once(id, state) {
            once(b, &a, FinishReason::Normal, false);
        }
        true
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
}

#[derive(Debug)]
struct Suspend {
    limit: i32,
    doze: bool,
    refresh: bool,
    protect: bool,
}
pub(super) fn suspend(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Suspend {
        limit: d.whole("_suspendableLimitedTimes")?,
        doze: d.truth("_discardableInDoze")?,
        refresh: d.truth("_checkFinishedBuffWhenStopAffect")?,
        protect: d.truth("_keepSkillStateWhenStunned")?,
    }))
}
impl SkillClass for Suspend {
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        let u = b.unit(id);
        b.skill_affecting(id)
            && (self.limit < 0 || b.skill(id).state.count <= self.limit)
            && !u.stunned()
            && !u.has(Flag::Frozen)
            && !u.has(Flag::Levitate)
            && (self.doze || !u.has(Flag::Doze))
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if self.discardable(b, id) {
            b.discard_skill(id, self.refresh);
            true
        } else {
            b.begin_skill(id)
        }
    }
    fn protected(&self, b: &Battle, id: Id) -> bool {
        self.protect || b.skill(id).fields.protect && b.ability(&b.main_skill(id)).cast.predelay
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
    }
}

#[derive(Debug)]
struct Ammo {
    finish: bool,
    discard: bool,
    main: bool,
    raw: bool,
    mode: i32,
    extra: bool,
    valid: bool,
}
pub(super) fn ammo(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(Unused::Battle, &["_hideProgressOnAffect"]);
    Ok(Arc::new(Ammo {
        finish: d.truth("_finishSkillWithProgress")?,
        discard: d.truth("_canDiscardRemainingCount")?,
        main: d.truth("_fetchFromMainAttack")?,
        raw: d.truth("_fromMainRawAttack")?,
        mode: d.whole("_modeIndex")?,
        extra: d.truth("_useExtraModeProgress")?,
        valid: d.truth("_checkBulletProgressValid")?,
    }))
}
impl Ammo {
    // 2A66910/2A66D8C: exclude the current mode when collecting additional counters.
    fn sources(&self, b: &Battle, id: Id) -> Vec<(AbilityRef, usize)> {
        let u = b.unit(id);
        let fields = &b.skill(id).fields;
        let mut sources = vec![];
        let mut add = |a: Option<AbilityRef>| {
            if let Some(pair) = a
                .and_then(|a| Some((a.clone(), b.behaviour_index::<Count>(&a)?)))
                .filter(|pair| !sources.contains(pair))
            {
                sources.push(pair);
            }
        };
        if fields.counter {
            add(Some(b.main_skill(id)));
        }
        if self.main
            && (self.mode < 0
                || self.mode == u.mode as i32
                || fields.counter_modes.contains(&(u.mode as i32)))
        {
            add(if self.raw {
                b.raw_channel(id, Channel::Attack)
            } else {
                b.channel(id, Channel::Attack)
            });
            if self.extra {
                for &mode in fields.counter_modes.iter().chain([&self.mode]) {
                    if mode != u.mode as i32 {
                        add(u.modes.get(mode as usize).and_then(|m| m.attack.clone()));
                    }
                }
            }
        }
        sources
    }
}
impl SkillClass for Ammo {
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        let sources = self.sources(b, id);
        let (a, i) = sources.first()?;
        if !self.extra {
            return Some(b.behaviour::<Count>(a, *i).progress());
        }
        let mut used = 0;
        let mut max = 0;
        for (a, i) in sources {
            let c = b.behaviour::<Count>(&a, i);
            max += c.maximum + c.addition;
            used += c.used;
        }
        Some((Fp::from(max - used) / Fp::from(max.max(1))).clamp(Fp::from(0), Fp::from(1)))
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        if !self.discard
            || !b.skill_affecting(id)
            || !b.unit(id).can_use_ability()
            || b.unit(id).has(Flag::Levitate)
        {
            return false;
        }
        let Some(progress) = self.progress(b, id) else {
            return false;
        };
        let limit = b
            .skill(id)
            .board
            .int("ammo_discard_limit_count")
            .unwrap_or(-1);
        (limit <= 0 || b.skill(id).state.discards < limit)
            && (!self.valid || progress.above(Fp::from(0)))
    }
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if self.discardable(b, id) {
            b.skill_mut(id).state.discards += 1;
            b.discard_skill(id, false);
            true
        } else {
            b.begin_skill(id)
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(id, state, None)
    }
    fn tick(&self, b: &mut Battle, id: Id, _: Fp) {
        auto(b, id);
        if !self.finish || !b.skill_affecting(id) {
            return;
        }
        if !self.progress(b, id).is_some_and(|p| p.near(Fp::from(0))) {
            return;
        }
        let sources = self.sources(b, id);
        if sources
            .iter()
            .all(|(a, i)| b.behaviour::<Count>(a, *i).ready_to_reset)
        {
            for (a, i) in sources {
                b.behaviour_mut::<Count>(&a, i).reset();
            }
            let a = b.main_skill(id);
            b.stop_affect(&a);
            b.reset_cooldown(&a, false);
        }
    }
}

#[derive(Debug)]
struct Cost(Option<Retrigger>);
#[derive(Debug)]
struct Retrigger {
    key: String,
    limit: i32,
    interval: Fp,
    outside: bool,
    modes: Vec<i32>,
}
pub(super) fn cost(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Cost(None)))
}
pub(super) fn retrigger(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &[
            "_emitRetriggerSignal",
            "_showRetriggerAbilityRange",
            "_logSimpleEventWhenRetrigger",
        ],
    );
    let modes = if d.truth("_canRetriggerInSpecificMode")? {
        d.members("_modes", &[], Skills("require mode indices"))?
    } else {
        d.ignore(Unused::Native, &["_modes"]);
        vec![]
    };
    Ok(Arc::new(Cost(Some(Retrigger {
        key: d.word("_retriggerCostKey")?.unwrap_or_default(),
        limit: d.whole("_maxRetriggerCount")?,
        interval: Fp::from_float(d.real("_retriggerInterval")?),
        outside: d.truth("_allowRetriggerOutsideSkill")?,
        modes,
    }))))
}
// 2A72778: the secondary debit has all three shared bits, also on the main cast of this subtype.
const SECONDARY: u32 = 2 | 64 | 0x20000;
impl SkillClass for Cost {
    fn init(&self, b: &mut Battle, id: Id) {
        b.attach_main_skill(id);
        if let Some(k) = b.skill(id).retrigger {
            let a = b.unit(id).parts[k.0].clone();
            b.attach_ability(&a, id, false);
        }
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        b.cast_available(id)
            && b.game()
                .is_some_and(|g| g.cost() >= b.skill(id).board.int("cost").unwrap_or(0).max(0))
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        b.cast_main(
            id,
            state,
            Some(if self.0.is_some() { SECONDARY } else { 0x40000 }),
        )
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        let s = &mut b.skill_mut(id).state;
        s.retrigger_left = (s.retrigger_left - dt).max(Fp::from(0));
        auto(b, id);
    }
    fn retrigger(&self, b: &mut Battle, id: Id) -> bool {
        let Some(r) = &self.0 else { return false };
        let s = b.skill(id);
        let Some(k) = s.retrigger else { return false };
        let a = b.unit(id).parts[k.0].clone();
        let cost = s.board.int(&r.key).unwrap_or(0);
        let limit = s.board.int("max_retrigger_cnt").unwrap_or(r.limit);
        if !b.skill_owner_ready(id)
            || !b.ready(&a)
            || limit >= 0 && s.state.retriggers >= limit
            || s.state.retrigger_left.above(Fp::from(0))
            || !r.modes.is_empty() && !r.modes.contains(&(b.unit(id).mode as i32))
            || b.game().is_none_or(|g| g.cost() < cost)
        {
            return false;
        }
        if !b.skill_affecting(id) {
            if !r.outside || !self.available(b, id) {
                return false;
            }
            b.skill_mut(id).state.retrigger_pending = true;
            return b.begin_skill(id);
        }
        if cost != 0 && !b.modify_cost_with(Some(id), -cost, SECONDARY) {
            return false;
        }
        b.skill_mut(id).state.retriggers += 1;
        b.skill_mut(id).state.retrigger_left = r.interval;
        let target = b.skill_trigger(id).and_then(|t| b.trigger_target(&t));
        if target.is_some() {
            b.cast_on(&a, target, None, false);
        } else {
            b.cast_direct(&a, None, false);
        }
        b.notify_ability(&a, BuffEvent::SkillRetriggered);
        true
    }
}

#[derive(Debug)]
struct SkillBuff {
    during: bool,
}
pub(super) fn during(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(SkillBuff { during: true }))
}
pub(super) fn after(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(SkillBuff { during: false }))
}
impl SkillBehaviour for SkillBuff {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        if !matches!(event, SkillEvent::Start | SkillEvent::End) {
            return;
        }
        if self.during == (event == SkillEvent::Start) {
            let board = b.skill(id).board.clone();
            for data in b.skill(id).behaviours[i].1.buffs.clone() {
                if let Some(buff) = b.new_buff(
                    id,
                    Some(id),
                    &AbilityBuff {
                        data,
                        board: board.clone(),
                    },
                    Some(&crate::entity::AbilityPtr::new(b, &b.main_skill(id))),
                ) {
                    b.skill_mut(id).behaviours[i].1.given.push(buff);
                }
            }
        } else {
            for buff in std::mem::take(&mut b.skill_mut(id).behaviours[i].1.given) {
                b.remove_buff(buff);
            }
        }
    }
}
#[derive(Debug)]
struct ModifySp {
    cost: i32,
    kind: Option<i32>,
    reset: bool,
}
pub(super) fn modify_sp(d: &mut dyn Fields) -> Result<Behaviour> {
    let kind = d.truth("_modifySpType")?.then_some(d.whole("_spType")?);
    Ok(Arc::new(ModifySp {
        cost: d.whole("_spCost")?,
        kind,
        reset: d.truth("_resetWhenSkillEnd")?,
    }))
}
impl SkillBehaviour for ModifySp {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        if event == SkillEvent::Succeed {
            let mut config = b.skill(id).config;
            b.skill_mut(id).behaviours[i].1.saved.get_or_insert(config);
            config.cost = b.skill(id).board.int("sp").unwrap_or(self.cost);
            if let Some(kind) = self.kind {
                config.kinds = kind;
            }
            b.update_sp_data(id, config, self.kind.is_none());
        } else if event == SkillEvent::Leave || event == SkillEvent::End && self.reset {
            if let Some(old) = b.skill_mut(id).behaviours[i].1.saved.take() {
                b.update_sp_data(id, old, self.kind.is_none());
            }
        }
    }
}
use crate::engine::{BlackboardValue, PeriodicTimer};
use crate::entity::ProgressAction;

#[derive(Debug)]
struct SubTalents;
pub(super) fn subtalents(_: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(SubTalents))
}
impl SkillBehaviour for SubTalents {
    fn owns_subtalents(&self) -> bool {
        true
    }
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        for k in b.skill(id).behaviours[i].1.sub.clone() {
            let a = b.unit(id).parts[k.0].clone();
            match event {
                SkillEvent::Postprocess => b.activate_ability(&a, false),
                SkillEvent::Start if !b.unit(id).dummy && !b.ability(&a).attached => {
                    b.activate_ability(&a, true);
                    b.attach_ability(&a, id, false);
                }
                SkillEvent::End if b.ability(&a).attached => {
                    b.detach_ability(&a);
                    b.activate_ability(&a, false);
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug)]
struct Progress {
    inherit: String,
    progress: String,
    duration: String,
    respawn: String,
    in_place: String,
    reset: Blackboard,
    add: Blackboard,
    remove: Blackboard,
}
impl Progress {
    // _ResetSharedData 2A5FCF4: the serialized assignments come last, even for the same key.
    fn reset(&self, b: &mut Battle, id: Id) {
        let board = b.shared_data(id);
        for k in [&self.respawn, &self.in_place, &self.progress, &self.inherit] {
            board.put(k, BlackboardValue::Number(0.));
        }
        board.assign(&self.reset);
    }
}
pub(super) fn progress(d: &mut dyn Fields) -> Result<Behaviour> {
    let mut key = |k| d.word(k).map(Option::unwrap_or_default);
    let hook = Progress {
        inherit: key("_inherateProgressFromSharedBlackboardBBKey")?,
        progress: key("_skillProgressBBKey")?,
        duration: key("_skillDurationBBKey")?,
        respawn: key("_respawnBBKey")?,
        in_place: key("_respawnInPlaceBBKey")?,
        reset: super::buff::own_board(d, "_resetBlackboard")?,
        add: super::buff::own_board(d, "_addRespawnBlackboard")?,
        remove: super::buff::own_board(d, "_removeRespawnBlackboard")?,
    };
    Ok(Arc::new(hook))
}
impl SkillBehaviour for Progress {
    fn progress(&self, b: &mut Battle, id: Id, i: usize, action: ProgressAction) -> Option<bool> {
        let progress = match action {
            ProgressAction::Lock => {
                b.skill_mut(id).state.locked_progress = Some(b.skill_progress(id));
                b.skill_mut(id).state.progress_timer = None;
                return Some(true);
            }
            ProgressAction::Unlock => {
                let Some(p) = b.skill(id).state.locked_progress else {
                    return Some(true);
                };
                p
            }
            ProgressAction::Restore => {
                if !b.shared_data(id).truth(&self.inherit).unwrap_or(false) {
                    return Some(false);
                }
                let Some(duration) = b.skill(id).board.number(&self.duration) else {
                    return Some(false);
                };
                b.skill_mut(id).state.remaining = Fp::from_float(duration);
                let value = b.shared_data(id).number(&self.progress).unwrap_or_default();
                if let Some(data) = b.skill(id).behaviours[i].1.buffs.first().cloned() {
                    b.new_buff(
                        id,
                        Some(id),
                        &AbilityBuff {
                            data,
                            board: b.skill(id).board.clone(),
                        },
                        Some(&crate::entity::AbilityPtr::new(b, &b.main_skill(id))),
                    );
                }
                self.reset(b, id);
                Fp::from_float(value)
            }
        };
        let state = &mut b.skill_mut(id).state;
        let mut timer = PeriodicTimer::new(state.remaining);
        timer.remaining = timer.period * progress;
        state.locked_progress = Some(progress);
        state.progress_timer = Some(timer);
        Some(true)
    }
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        match event {
            SkillEvent::Start => {
                b.skill_mut(id).state.remaining = b.ability(&b.main_skill(id)).cooldown.remaining;
                b.skill_mut(id).state.progress_timer = None;
            }
            SkillEvent::End => b.skill_mut(id).state.progress_timer = None,
            SkillEvent::Leave => {
                b.skill_mut(id).state.progress_timer = None;
                // OnOwnerFinish 2A5FE04: moving in place preserves the tile, not a normal finish.
                if b.unit(id).finish_reason == Some(crate::engine::Reason::MoveLikeRespawnSelf) {
                    let add = b.shared_data(id).truth(&self.in_place) == Some(true);
                    b.shared_data(id)
                        .assign(if add { &self.add } else { &self.remove });
                    b.exclude_from_tile_reset(id, add);
                } else {
                    self.reset(b, id);
                }
            }
            SkillEvent::Tick(dt) => {
                let state = &mut b.skill_mut(id).state;
                let Some(timer) = &mut state.progress_timer else {
                    return;
                };
                timer.update(dt);
                state.locked_progress = Some(Fp::from(1) - timer.progress());
                if timer.ready() {
                    state.progress_timer = None;
                    state.locked_progress = None;
                    if let Some(data) = b.skill(id).behaviours[i].1.buffs.get(1).cloned() {
                        b.new_buff(
                            id,
                            Some(id),
                            &AbilityBuff {
                                data,
                                board: b.skill(id).board.clone(),
                            },
                            Some(&crate::entity::AbilityPtr::new(b, &b.main_skill(id))),
                        );
                    }
                    b.interrupt_skill(id);
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug)]
struct Chant {
    stop: bool,
}
pub(super) fn chant(d: &mut dyn Fields) -> Result<Behaviour> {
    Ok(Arc::new(Chant {
        stop: d.truth("_suspendableWhenMainChant")?,
    }))
}
impl SkillBehaviour for Chant {
    fn chant(&self, board: &Blackboard) -> Option<(Fp, bool)> {
        let time = board.number("chant_duration")?;
        Some((Fp::from_float(time), self.stop))
    }
    fn event(&self, b: &mut Battle, id: Id, _: usize, event: SkillEvent) {
        if matches!(event, SkillEvent::Tick(_))
            && b.skill(id).state.chanting
            && !b.skill_owner_ready(id)
            && b.character(id).state() == Character::SKILL
        {
            b.request_state(id, crate::entity::StateMachine::DEFAULT);
        }
    }
}
