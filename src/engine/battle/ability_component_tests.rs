//! Regression witnesses for P5 §36. The parts below enter through the same component graph as a prefab.
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, keys, run_for};
use super::event_tests::{costs, heard};
use super::projectile_tests::{OVER, arrow, fire, shooter};
use super::side_tests::{advance_until, start};
use crate::engine::ability::{
    AbilityClass, Animated, AttackHook, BehaviourClass, Channel, Clock, EasyToStart, Face, ResetAt,
};
use crate::engine::action::ActionList;
use crate::engine::{
    Arg, BattleController, BattleEvent, Blackboard, BlackboardValue, BuffEvent, Fp, InstanceId,
    Listener, ObjectPtr, OptionsData, RangeOptions, UnitEvent, Validator, ValidatorClass,
};
use crate::entity::{
    AbilityEvent, AbilityRef, AbilitySpec, Animation, Assignment, Attribute, BuffData,
    ComponentKey, Contacts, DamageType, Family, FinishReason, Metadata, Mode, NORMAL, PartState,
    Replaced, Spared, SpeedTiming, TargetSource, TargetTiming, Timeline, Toucher,
};
use crate::parts::ability::hit::BasicAttack;
use crate::parts::ability::{attack, aura, buff as ability_buff, group, passive};
use crate::parts::behaviour::counter::{Count, EventCounter};
use std::sync::{Arc, Mutex};

impl BattleController {
    pub(super) fn part(&self, id: InstanceId, index: usize) -> &crate::entity::Ability {
        self.ability(&self.unit(id).parts[index])
    }
    pub(super) fn part_mut(&mut self, id: InstanceId, index: usize) -> &mut crate::entity::Ability {
        let a = self.unit(id).parts[index].clone();
        self.ability_mut(&a)
    }
    pub(super) fn direct(&mut self, id: InstanceId, key: ComponentKey, first: bool) -> bool {
        self.cast_direct(&self.unit(id).parts[key.0].clone(), None, first)
    }
    pub(super) fn cut(&mut self, id: InstanceId, key: ComponentKey) {
        self.interrupt_ability(&self.unit(id).parts[key.0].clone());
    }
    pub(super) fn test_damage(
        &mut self,
        source: Option<InstanceId>,
        target: InstanceId,
        kind: crate::entity::DamageType,
        cached: Option<bool>,
        atk: Fp,
        scale: Fp,
    ) -> crate::engine::Modifier {
        let state = self.make_hit(scale);
        self.hit_states.get_mut(&state).cached = atk;
        let hit = crate::parts::node::hit::Damage {
            state,
            kind,
            cached,
            way: crate::entity::MELEE,
            attack: crate::entity::NORMAL,
            dynamic: false,
        };
        hit.calculate(self, source, target, Some(target)).unwrap()
    }
    pub(super) fn hook_attack(
        &mut self,
        id: InstanceId,
        target: InstanceId,
    ) -> (AbilityRef, InstanceId) {
        assert!(self.before_channel(id, Channel::Attack));
        let a = self.channel(id, Channel::Attack).unwrap();
        let target = self
            .unit(id)
            .replacement
            .as_ref()
            .and_then(|r| r.trigger.as_ref())
            .and_then(|t| self.trigger_target(t))
            .unwrap_or(target);
        (a, target)
    }
}

impl crate::entity::Combat {
    pub(super) fn passive(&mut self, buff: crate::entity::AbilityBuff) -> ComponentKey {
        let mut part = spec(passive::Passive);
        Arc::make_mut(&mut part.meta).passive = vec![buff.data].into();
        Arc::make_mut(&mut part.meta).passive_on_dummy = true;
        let key = ComponentKey(self.abilities.len());
        self.abilities.push(part);
        self.assigned.push((
            key,
            Assignment {
                board: buff.board,
                ..assignment()
            },
        ));
        key
    }
    pub(super) fn passive_talent(
        &mut self,
        mode: Option<usize>,
        dummy: bool,
        passives: Vec<crate::entity::AbilityBuff>,
    ) -> crate::entity::TalentSpec {
        let mut passives = passives.into_iter();
        let key = self.passive(passives.next().expect("one passive"));
        let meta = Arc::make_mut(&mut self.abilities[key.0].meta);
        meta.passive = meta
            .passive
            .iter()
            .cloned()
            .chain(passives.map(|b| b.data))
            .collect();
        talent(key, mode, dummy)
    }
}
pub(super) fn talent(
    key: ComponentKey,
    mode: Option<usize>,
    dummy: bool,
) -> crate::entity::TalentSpec {
    let data = assignment();
    crate::entity::TalentSpec {
        key: Default::default(),
        path: 0.into(),
        class: Arc::new(crate::parts::talent::Ordinary),
        ability: Some(key),
        mode,
        dummy,
        trigger: None,
        grants: vec![],
        raw: data.board.clone(),
        data,
    }
}
impl crate::entity::ModeSpec {
    pub(super) fn empty(&self, path_id: i64) -> Self {
        Self {
            path_id,
            combat: None,
            attack: None,
            trigger: None,
            generals: vec![],
            ..self.clone()
        }
    }
}

pub(super) fn owner() -> (BattleController, InstanceId) {
    let mut b = start(load("main_00-01", &[(SPOT, 160, (2, 2), 3)]));
    advance_until(&mut b, |b| {
        b.operators()
            .any(|(id, _)| b.unit(id).located && b.alive(id))
    });
    let id = b.operators().next().unwrap().0;
    (b, id)
}
pub(super) fn assignment() -> Assignment {
    Assignment {
        family: Family::General,
        signal: Some("test".into()),
        board: Arc::new(Blackboard::default()),
        range: RangeOptions {
            id: None,
            radius: -1.,
        },
    }
}
pub(super) fn spec(class: impl AbilityClass + 'static) -> AbilitySpec {
    AbilitySpec {
        name: "TestAbility",
        path: 0,
        class: Arc::new(class),
        meta: Arc::new(Metadata {
            name: "ability".into(),
            object_name: "part".into(),
            prefix: "".into(),
            signal: None,
            interrupt_on_detach: false,
            standard: true,
            ignore_dead: false,
            passive_on_dummy: false,
            force_harm: false,
            passive: Arc::default(),
        }),
        selector: None,
        range: None,
        active: true,
        behaviours: Vec::new(),
        children: Vec::new(),
    }
}
pub(super) fn install(b: &mut BattleController, id: InstanceId, spec: AbilitySpec) -> AbilityRef {
    let a = b.make_abilities(id, &[spec]).pop().unwrap();
    b.give_ability(&a, id, &assignment());
    b.attach_ability(&a, id, false);
    a
}

pub(super) fn easy() -> EasyToStart {
    EasyToStart {
        event: false,
        break_on_death: false,
        reset: ResetAt::Half,
    }
}
pub(super) fn animated() -> Animated {
    Animated {
        base: easy(),
        clock: Clock::Specified,
        period: 2.,
        delay: 0.,
        escape: Fp::from(0),
        cap: -1.,
        keys: Default::default(),
        ends: Default::default(),
        face: Face::Keep,
        force_face: false,
        first_down: false,
        only_last: false,
        slow: false,
        ignore_palsy: false,
        source: TargetSource::None,
        timing: TargetTiming::Start,
        include: false,
        empty: false,
        buffs: Arc::default(),
    }
}
pub(super) fn grant(key: &str, seconds: i32) -> Arc<BuffData> {
    let mut data = buff(key, &[]);
    data.lifetime = Some(Fp::from(seconds));
    Arc::new(data.into())
}

#[derive(Debug)]
struct Probe {
    answer: Option<f32>,
    log: Arc<Mutex<Vec<usize>>>,
}
#[derive(Clone, Default)]
struct Calls {
    ticks: usize,
    finishes: usize,
    spells: usize,
    targets: usize,
}
impl BehaviourClass for Probe {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Calls::default())
    }
    fn speed(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        i: usize,
        _: SpeedTiming,
    ) -> Option<f32> {
        self.log.lock().unwrap().push(i);
        self.answer
    }
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, ev: AbilityEvent) {
        if ev == AbilityEvent::SpellOn {
            b.behaviour_mut::<Calls>(a, i).spells += 1;
        }
    }
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        _: Option<InstanceId>,
    ) {
        b.behaviour_mut::<Calls>(a, i).targets += 1;
    }
    fn cast_finish(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: FinishReason) {
        assert!(!b.ability(a).cast.active && b.ability(a).cast.targets.is_empty());
        b.behaviour_mut::<Calls>(a, i).finishes += 1;
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        b.behaviour_mut::<Calls>(a, i).ticks += 1;
    }
}
fn probe() -> Arc<Probe> {
    Arc::new(Probe {
        answer: None,
        log: Arc::default(),
    })
}

// 3113858 ties the jobs and subscriptions to each component, not to the shared class.

pub(super) fn basic() -> BasicAttack {
    BasicAttack {
        base: animated(),
        kind: DamageType::Physical,
        extra: None,
        scale: Fp::from(2),
        key: "factor".into(),
        attack: NORMAL,
        dynamic: false,
        deliver: false,
        element: None,
        ratio: 0.,
    }
}

// 30194E0 rolls once per cast, before all three targets and both spells.

fn sequence(always_next: bool, stop_if_idle: bool) -> AbilitySpec {
    spec(group::Group {
        plan: Arc::new(group::Sequence {
            skip_repeated_data: false,
            stop_if_idle,
            longest: false,
            always_next,
            skip_failed: false,
            check: false,
            fire: false,
            stop: true,
            reset: false,
            interruptible: Vec::new(),
            stop_on_death: false,
            at_point: false,
            loops: Vec::new(),
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: true,
        escape: false,
    })
}

struct SwitchAttack {
    next: AbilityRef,
    log: Arc<Mutex<Vec<&'static str>>>,
    veto: bool,
}
impl AttackHook for SwitchAttack {
    fn before(&self, b: &mut BattleController, id: InstanceId, _: Channel, _: &AbilityRef) -> bool {
        self.log.lock().unwrap().push("skill");
        if self.veto {
            return false;
        }
        b.register_replacement(
            id,
            Replaced {
                by: crate::entity::Registrant::Talent(1),
                cancel_on_miss: false,
                ability: self.next.clone(),
                trigger: None,
            },
        );
        true
    }
    fn after(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        kind: Channel,
        a: &AbilityRef,
        _: FinishReason,
    ) {
        assert_eq!(kind, Channel::Attack);
        assert_eq!(a, &self.next);
        self.log.lock().unwrap().push("after");
    }
}

#[derive(Debug)]
struct AliveBelowFull;
impl ValidatorClass for AliveBelowFull {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        b.unit(id).hp < b.unit(id).max_hp()
    }
}
pub(super) fn aura_grants() -> aura::Grants {
    let options = OptionsData {
        side: 0,
        any_side: true,
        motion: (true, true),
        category: OptionsData::DEFAULT,
        advanced: false,
        excluded_buffs: vec![],
        unit_types: None,
        ignore_target_free: false,
        only_some: false,
        spared: Spared {
            flag: None,
            combos: 0,
        },
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: 0,
    };
    aura::Grants {
        buffs: vec![grant("aura", 5)].into(),
        own: aura::SelfOption::Default,
        remove: true,
        check: Validator {
            children: Vec::new(),
            class: Arc::new(AliveBelowFull),
            options: Arc::new(options),
        },
    }
}
fn aura_crowd(real_check: bool) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    aura_crowd_with(real_check, aura_grants())
}
fn aura_crowd_with(
    real_check: bool,
    grants: aura::Grants,
) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    let (mut b, owner) = super::buff_tests::crowd();
    let ids = b.blocked_by(owner).try_into().unwrap();
    let mut s = spec(aura::Aura {
        grants,
        leave: true,
        once: false,
        fake_death: false,
        real_check,
    });
    s.range = Some(crate::entity::RangeId(0));
    let a = install(&mut b, owner, s);
    for id in ids {
        b.unit_mut(id).hp = b.unit(id).max_hp() - Fp::from(1);
    }
    (b, a, ids)
}

fn aura_off(b: &BattleController, at: usize) -> Vec<u32> {
    b.trace().unwrap()[at..]
        .iter()
        .filter_map(|r| match r.event {
            crate::trace::Event::BuffOff { uid, .. } => Some(uid),
            _ => None,
        })
        .collect()
}

pub(super) fn blocking_operator() -> (BattleController, InstanceId, AbilityRef) {
    let (mut b, id) = owner();
    advance_until(&mut b, |b| b.enemies().any(|(i, _)| b.alive(i)));
    let enemy = b.enemies().find(|(i, _)| b.alive(*i)).unwrap().0;
    let combat = install(&mut b, id, spec(animated()));
    b.unit_mut(id).modes[0].combat = Some(combat.clone());
    b.hold(id, &[enemy]);
    (b, id, combat)
}
