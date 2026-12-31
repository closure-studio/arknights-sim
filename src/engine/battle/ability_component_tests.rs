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
/// 2689A08
#[test]
fn locked_targets_distinguish_an_empty_standard_cast_from_a_nonstandard_one() {
    let (mut b, id) = owner();
    let a = install(&mut b, id, spec(animated()));
    assert_eq!(b.ability(&a).locked_targets(), Some([].as_slice()));
    let ptr = ObjectPtr::new(&b, id);
    b.ability_mut(&a).cast.targets.extend([ptr, ptr]);
    assert_eq!(b.ability(&a).locked_targets(), Some([ptr, ptr].as_slice()));
    Arc::make_mut(&mut b.ability_mut(&a).meta).standard = false;
    assert_eq!(b.ability(&a).locked_targets(), None);
}

#[test]
fn an_own_signal_stands_behind_the_given_one() {
    let (mut b, id) = owner();
    let mut own = spec(animated());
    Arc::make_mut(&mut own.meta).signal = Some("own".into());
    let a = install(&mut b, id, own);
    for (given, expected) in [
        (Some("given"), "given.own"),
        (Some(""), "own"),
        (None, "own"),
    ] {
        let signal = given.map(Arc::from);
        b.give_ability(
            &a,
            id,
            &Assignment {
                signal,
                ..assignment()
            },
        );
        assert_eq!(b.ability(&a).signal.as_deref(), Some(expected));
    }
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
#[test]
fn two_channeling_components_stop_and_resubscribe_independently() {
    use crate::parts::behaviour::animation::Channeling;
    let (mut b, id) = owner();
    let part = Arc::new(Channeling {
        default: Default::default(),
        down: None,
        up: None,
        front: false,
        face_default: false,
        wait_finish: true,
        attack_finish: false,
        finish_delay: None,
        anim_end: false,
        skip_on_recovery: false,
        first_only: false,
        end_delay: None,
        idle: false,
    });
    let mut s = spec(animated());
    s.behaviours = vec![part.clone(), part];
    let a = install(&mut b, id, s);
    let [first, second] = [0, 1].map(|i| b.ability(&a).behaviours[i].host);
    let running = |b: &BattleController| [first, second].map(|h| b.host_running(h));
    for _ in 0..2 {
        assert!(b.cast_direct(&a, None, false));
        assert_eq!(running(&b), [true, true]);
        b.stop_all_battle_coroutines(first);
        assert_eq!(running(&b), [false, true]);
        b.emit(UnitEvent::Stunned(true), id, Arg::Nothing);
        assert_eq!(running(&b), [false, false]);
        b.emit(UnitEvent::Stunned(false), id, Arg::Nothing);
        assert_eq!(running(&b), [true, true]);
        assert!(b.interrupt_ability(&a));
        b.emit(UnitEvent::Stunned(false), id, Arg::Nothing);
        assert_eq!(running(&b), [false, false]);
    }
}

#[test]
fn direct_overwrite_drops_the_old_callback_and_the_first_frame_skips_every_hook() {
    // D37/D53: attack.rs:354 used a global host; entity/ability.rs:459 skipped only the timer.
    let (mut b, id) = owner();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut s = spec(animated());
    for answer in [Some(0.75), None, Some(1.5)] {
        s.behaviours.push(Arc::new(Probe {
            answer,
            log: log.clone(),
        }));
    }
    let a = install(&mut b, id, s);
    assert_eq!(*log.lock().unwrap(), [2, 1, 0]);
    assert_eq!(b.ability(&a).speed, 0.75);
    let discarded = Arc::new(
        |_: &mut BattleController, _: &AbilityRef, _: FinishReason, _: bool| {
            panic!("discarded cast finished")
        },
    );
    assert!(b.cast_direct(&a, Some(discarded), false));
    assert!(!b.cast_on(&a, Some(id), None, false));
    assert!(b.cast_at(&a, (4., 7.), None, true));
    assert_eq!(b.ability(&a).cast.point, (4., 7.));
    assert_eq!(b.ability(&a).cast.input, None);
    b.tick_abilities(id, b.delta_play_time_fp());
    assert_eq!(b.behaviour::<Calls>(&a, 0).ticks, 0);
    assert_eq!(b.ability(&a).cooldown.remaining, Fp::from(2));
    b.activate_ability(&a, false);
    run_for(&mut b, 2);
    let calls = b.behaviour::<Calls>(&a, 0);
    assert_eq!((calls.spells, calls.finishes), (0, 0));
    assert!(!b.cast_direct(&a, None, false));
    b.detach_ability(&a);
    assert!(!b.ability(&a).cast.active);
}

#[test]
fn loss_reads_the_count_before_the_next_pre_delay_resets_it() {
    // D11: attack.rs:656 cleaned both timers. The previously successful cast now keeps its remainder.
    let (mut b, id) = owner();
    let a = install(&mut b, id, spec(animated()));
    assert!(b.cast_direct(&a, None, false));
    assert!(b.finish_cast(&a, FinishReason::TargetDead, false));
    assert!(b.ready(&a));
    assert!(b.cast_direct(&a, None, false));
    run_for(&mut b, 1);
    assert_eq!(b.ability(&a).cast.spells, 1);
    assert!(b.cast_direct(&a, None, false));
    assert!(b.ability(&a).cast.predelay);
    assert!(b.finish_cast(&a, FinishReason::TargetDead, false));
    assert_eq!(b.ability(&a).cooldown.remaining, Fp::from(2));
    assert!(!b.finish_cast(&a, FinishReason::Normal, true));
}

#[test]
fn a_once_callback_may_recast_after_the_standing_callback() {
    let (mut b, id) = owner();
    let a = install(&mut b, id, spec(animated()));
    b.ability_mut(&a).on_finish = Some(Arc::new(|b, a, _, _| {
        assert!(!b.ability(a).cast.active);
        b.assign_ability_board(a, "seen", BlackboardValue::Number(1.));
    }));
    assert!(b.cast_direct(
        &a,
        Some(Arc::new(|b, a, _, _| {
            assert_eq!(b.board(Some(&b.ability(a).board)).int("seen"), Some(1));
            assert!(b.cast_direct(a, None, true));
        })),
        false
    ));
    b.interrupt_ability(&a);
    assert!(b.ability(&a).cast.active && b.ability(&a).cast.first);
    assert!(b.ability(&a).cast.once.is_none());
}

#[test]
fn a_live_hit_mount_follows_the_clip_and_elapsed_time_not_the_launch_pose() {
    use crate::entity::{Animation, Graphic, Marker, MountKind, MountTrack, Timeline, Track};
    let (mut b, id) = owner();
    let aim = b.aim_at(id, MountKind::HIT);
    for (name, y) in [("first", 1.), ("next", 4.)] {
        let timeline = Arc::new(Timeline {
            name: name.into(),
            duration: 1.,
            markers: vec![(0.25, Marker::Start), (0.75, Marker::End)].into(),
        });
        let track = Arc::new(Track::new(1, vec![[0., y, 0.], [0., y + 1., 0.]]));
        let mount = MountTrack {
            graphic: Graphic::upright([1.; 3]),
            faces: [Some(track.clone()), Some(track), None],
        };
        let clip = Animation {
            faces: [Some(timeline.clone()), Some(timeline.clone()), None],
            mounts: [(MountKind::HIT, Arc::new(mount))].into(),
            speed: 2.,
            looping: false,
        };
        Arc::make_mut(&mut b.unit_mut(id).clips)
            .0
            .insert(name.into(), Arc::new(clip));
    }
    assert_eq!(b.play_at_speed(id, "first", 1.), Some(0.5));
    b.tick_animation(id, 0.);
    let first = b.aim_point(&aim).unwrap().unwrap();
    b.tick_animation(id, 1. / 30.);
    let later = b.aim_point(&aim).unwrap().unwrap();
    assert!(later[1] > first[1]);
    b.play_at_speed(id, "next", 1.);
    assert_eq!(b.unit(id).playback.as_ref().unwrap().elapsed, 0.);
    assert_eq!(b.aim_point(&aim), Ok(Some(later))); // 2702970: no matching bake face.
    b.tick_animation(id, 1. / 30.);
    assert!(b.aim_point(&aim).unwrap().unwrap()[1] > later[1]);
}

#[test]
fn face_changes_sync_progress_and_the_first_live_hook_wins() {
    use crate::entity::{Animation, AnimationHook, Marker, Timeline};
    #[derive(Debug)]
    struct Level;
    impl crate::engine::env::Component for Level {}
    impl crate::engine::env::Manager for Level {
        fn firework_level(&self, _: &BattleController, _: crate::engine::env::Part) -> Option<i32> {
            Some(1)
        }
    }
    let (mut b, id) = owner();
    let face = |frames: f32, hit: f32| {
        Some(Arc::new(Timeline {
            name: "raw".into(),
            duration: frames / 30.,
            markers: vec![(hit / 30., Marker::Attack)].into(),
        }))
    };
    let clips = Arc::make_mut(&mut b.unit_mut(id).clips);
    clips.1 = crate::entity::Faces::Three { fallback: true };
    clips.0.insert(
        "base".into(),
        Arc::new(Animation {
            faces: [face(6., 2.), face(12., 3.), face(9., 5.)],
            mounts: Default::default(),
            speed: 1.,
            looping: false,
        }),
    );
    clips.0.insert(
        "other".into(),
        Arc::new(Animation {
            faces: [face(12., 2.), None, None],
            mounts: Default::default(),
            speed: 1.,
            looping: false,
        }),
    );
    let level = |n| AnimationHook {
        when: Some(Arc::new(crate::parts::env::firework("event".into(), n))),
        pairs: vec![["base".into(), "other".into()]],
        ..Default::default()
    };
    b.unit_mut(id).modes[0].animations = vec![level(1)].into();
    b.face_to(id, (1., 0.), true, false);
    assert_eq!(b.play_at_speed(id, "base", 1.), Some(6. / 30.));
    let active = |b: &BattleController| b.unit(id).playback.as_ref().unwrap().face.clone();
    assert_eq!(active(&b).markers[0].0, 2. / 30.);
    b.tick_animation(id, 2. / 30.);
    let mut replay = b.clone();
    let clock = |b: &BattleController| {
        let p = b.unit(id).playback.as_ref().unwrap();
        (p.elapsed, p.next)
    };
    assert!(replay.play_animation(id, "base", false));
    assert_eq!(clock(&replay), clock(&b));
    assert!(replay.play_animation(id, "base", true));
    assert_eq!(clock(&replay), (0., 0));
    let mut fork = b.clone();
    fork.face_to(id, (0., -1.), true, false);
    assert_eq!(fork.clip_time(id, "base").unwrap().0, 9. / 30.);
    assert_eq!(active(&fork).markers[0].0, 5. / 30.);
    assert!((fork.unit(id).playback.as_ref().unwrap().elapsed - 0.1).abs() < 1e-6);
    assert_eq!(active(&b).duration, 6. / 30.);
    let mut two = b.clone();
    Arc::make_mut(&mut two.unit_mut(id).clips).1 = crate::entity::Faces::Standard;
    two.face_to(id, (0., 1.), true, false);
    assert_eq!(active(&two).duration, 12. / 30.);
    assert!((two.unit(id).playback.as_ref().unwrap().elapsed - 4. / 30.).abs() < 1e-6);
    two.unit_mut(id).modes[0].animations = vec![AnimationHook {
        excluded: vec!["other".into()],
        disabled: vec![["raw".into(), "base".into()]],
        ..Default::default()
    }]
    .into();
    assert!(two.clip_time(id, "other").is_none());
    assert!(two.clip_time(id, "base").is_some());
    assert_eq!(two.play_at_speed(id, "base", 1.), Some(0.));
    assert!((two.unit(id).playback.as_ref().unwrap().elapsed - 4. / 30.).abs() < 1e-6);
    b.test_manager("event", Level);
    assert_eq!(b.clip_time(id, "base").unwrap().0, 12. / 30.);
    b.unit_mut(id).modes[0].animations = vec![level(2)].into();
    assert_eq!(b.clip_time(id, "base").unwrap().0, 6. / 30.);
}
#[test]
fn a_directional_clip_does_not_choose_the_duration_and_one_frame_is_not_half_a_frame() {
    let (mut b, id) = owner();
    let mut s = animated();
    s.cap = 1.;
    s.keys = ["A".into(), "".into(), "Up".into()];
    s.ends[0] = "A".into();
    s.base.event = true;
    let clips = Arc::make_mut(&mut b.unit_mut(id).clips);
    for (name, duration, speed) in [("A", 2., 2.), ("Up", 4.5, 1.5)] {
        let t = Arc::new(Timeline {
            name: name.into(),
            duration,
            markers: vec![(0.75, crate::entity::Marker::Attack)].into(),
        });
        clips.0.insert(
            name.into(),
            Arc::new(Animation {
                speed,
                looping: false,
                faces: [Some(t.clone()), Some(t), None],
                mounts: Default::default(),
            }),
        );
    }
    b.set_direction(id, 0);
    b.face_to(id, (0., -1.), true, false);
    let a = install(&mut b, id, spec(s));
    assert!(b.cast_direct(&a, None, false));
    assert_eq!(b.ability(&a).cast.duration, Fp::from(1));
    assert_eq!(b.unit(id).playback.as_ref().unwrap().face.duration, 4.5);
    b.tick_animation(id, 0.25);
    assert_eq!(b.ability(&a).cast.attack_events, 0);
    b.tick_animation(id, 1. / 30.);
    assert_eq!(b.ability(&a).cast.attack_events, 1);
    assert!(b.finish_cast(&a, FinishReason::Normal, true));
    assert_eq!(b.unit(id).playback.as_ref().unwrap().speed, 2.);
    let time = Fp::from_float(0.02);
    assert!(!ResetAt::Half.due(time, Fp::from(1)));
    assert!(ResetAt::Frame.due(time, Fp::from(1)));
    assert!(ResetAt::Epsilon.due(Fp::from(0), time));
    assert!(!ResetAt::Never.due(Fp::from(0), time));
    // The same ability, timed by a clip that its unit has, or does not play.
    for (key, seconds) in [("Up", 3), ("Missing", 0)] {
        let mut s = animated();
        s.clock = Clock::Animation;
        s.delay = 1.5;
        s.keys[0] = key.into();
        let a = install(&mut b, id, spec(s));
        assert_eq!(b.cooldown(&a), Fp::from(seconds), "{key}");
        assert!(b.cast_direct(&a, None, false));
        let pre = b.ability(&a).class.pre_delay(&b, &a);
        assert_eq!(pre, Fp::from_float(1.5).min(Fp::from(seconds)), "{key}");
    }
}

#[test]
fn applying_attack_time_replaces_the_private_period_and_forces_speed() {
    let (mut b, id) = owner();
    let mut action = animated();
    action.keys[0] = "Attack".into();
    let a = install(&mut b, id, spec(action));
    let (length, speed) = b.clip_time(id, "Attack").unwrap();
    b.apply_attack_time(&a, Fp::from(4));
    assert_eq!(b.cooldown(&a), Fp::from(4));
    assert_eq!(b.ability(&a).speed, (1. / (4. / length)) * speed);
    assert!(b.ready(&a));
}

#[test]
fn active_buffs_stop_at_once_but_finish_after_the_cooldown_resets() {
    // 303B768 marks the buffs; 274DA1C finishes them at the next sweep.
    let (mut b, id) = owner();
    let class = ability_buff::ActiveBuff {
        base: easy(),
        buffs: vec![grant("short", 1), grant("long", 4)].into(),
        casting: false,
        update_on_spell: false,
        early: false,
        ignore_infinite: false,
        duration: false,
        pre: Fp::from(0),
        escape: Fp::from(0),
    };
    let a = install(&mut b, id, spec(class));
    assert!(b.cast_direct(&a, None, false));
    assert!(!keys(&b, id).contains(&"long"));
    run_for(&mut b, 2);
    assert!(!b.ability(&a).cast.active && b.affecting(&a));
    assert_eq!(b.cooldown(&a), Fp::from(4));
    assert!(keys(&b, id).contains(&"short"));
    let me = a.clone();
    let heard = Arc::new(Mutex::new(0));
    let count = heard.clone();
    let listener: Listener = Arc::new(move |b, _| {
        assert!(b.ability(&me).cooldown.ready());
        *count.lock().unwrap() += 1;
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::BuffFinish, false, &listener);
    assert!(!b.ability(&a).cooldown.ready());
    b.stop_affect(&a);
    assert_eq!(*heard.lock().unwrap(), 0);
    assert!(b.ready(&a));
    assert!(!keys(&b, id).contains(&"short"));
    assert!(!keys(&b, id).contains(&"long"));
    run_for(&mut b, 1);
    assert_eq!(*heard.lock().unwrap(), 2);
}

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
#[test]
fn shared_cache_follows_the_last_handout_but_not_node_replacement() {
    // D05: object/projectile.rs::launch kept the first value per shot instead.
    let (mut b, id) = owner();
    let a = install(
        &mut b,
        id,
        spec(shooter(basic(), arrow("projectile_arrow", 1., 5.))),
    );
    let old = b.damage_node(&a).unwrap();
    b.change_damage_kind(&a, DamageType::Physical);
    assert_eq!(b.damage_node(&a).as_ref(), Some(&old));
    assert_eq!(b.hit_state(&old).attack(None), None);
    assert!(b.shot_actions(&a, 1).is_none());
    assert_eq!(b.hit_state(&old).attack(None), None);
    let first = b.shot_actions(&a, 0).unwrap();
    let value = b.unit(id).atk();
    assert_eq!(b.hit_state(&old).attack(None), Some(value));
    let fork = b.clone();
    b.overwrite_raw(id, Attribute::Atk, value + Fp::from(100), true);
    let second = b.shot_actions(&a, 0).unwrap();
    assert_ne!(value, b.unit(id).atk());
    assert_eq!(b.hit_state(&old).attack(None), Some(b.unit(id).atk()));
    assert_eq!(fork.hit_state(&old).attack(None), Some(value));
    b.scale_attack(&a, Fp::from(3), false);
    b.scale_attack(&a, Fp::from(4), false);
    assert_eq!(b.hit_state(&old).scale, Fp::from(8));
    // It tells the scale of the prefab, which a caller for one hit gives back.
    assert_eq!(b.scale_shot(&a, Fp::from(1), OVER), Some(Fp::from(2)));
    let new = b.damage_node(&a).unwrap();
    assert_ne!(old, new);
    assert_eq!(b.hit_state(&new).attack(None), None);
    b.change_damage_kind(&a, DamageType::Arts);
    assert_eq!(b.hit_state(&b.damage_node(&a).unwrap()).scale, Fp::from(2));
    assert_eq!(b.hit_state(&old).scale, Fp::from(8));
    drop((first, second));
}

#[test]
fn two_flying_shots_keep_the_last_cache_on_the_retired_node() {
    // D05: 268BC30 hands out one action list, 30181C8 replaces it for future handouts.
    let (mut b, id) = owner();
    let shot = arrow("test", 10., 1.);
    let a = install(
        &mut b,
        id,
        spec(shooter(
            BasicAttack {
                kind: DamageType::Pure,
                ..basic()
            },
            shot.clone(),
        )),
    );
    let hp = b.unit(id).hp;
    for atk in [3, 5] {
        b.overwrite_raw(id, Attribute::Atk, Fp::from(atk), true);
        fire(&mut b, &a, &shot, id);
    }
    assert_eq!(b.unit(id).hp, hp);
    assert_eq!(b.scale_shot(&a, Fp::from(7), OVER), Some(Fp::from(2)));
    b.overwrite_raw(id, Attribute::Atk, Fp::from(11), true);
    run_for(&mut b, 5);
    assert_eq!(hp - b.unit(id).hp, Fp::from(2 * 5 * 2));
}

// 30194E0 rolls once per cast, before all three targets and both spells.
#[test]
fn one_accuracy_roll_is_shared_by_every_target_and_spell() {
    let (b, id) = super::buff_tests::crowd();
    let draws = |b: &mut BattleController| {
        [
            b.random_imp().drawn,
            b.random_trivial().drawn,
            b.map_random().drawn,
        ]
    };
    let targets: [InstanceId; 3] = b.blocked_by(id).try_into().unwrap();
    for (rate, rolls) in [(1., 0), (0.5, 1)] {
        let mut b = b.clone();
        let a = install(
            &mut b,
            id,
            spec(attack::MeleeAttack {
                base: basic(),
                input_first: false,
            }),
        );
        b.overwrite_raw(id, Attribute::HitratePhysical, Fp::from_float(rate), true);
        let [main, trivial, map] = draws(&mut b);
        assert!(b.cast_direct(&a, None, false));
        assert_eq!(draws(&mut b), [main + rolls, trivial, map]);
        let missed = b.ability(&a).missed;
        b.ability_mut(&a).cast.targets = targets.map(|t| ObjectPtr::new(&b, t)).to_vec();
        for _ in 0..2 {
            let before = targets.map(|t| b.unit(t).hp);
            assert!(b.spell(&a));
            for (t, hp) in targets.into_iter().zip(before) {
                assert_eq!(b.unit(t).hp < hp, !missed);
            }
            assert_eq!(draws(&mut b), [main + rolls, trivial, map]);
        }
        assert!(b.dice(1.));
        assert_eq!(b.random_trivial().uniform(&[7]), Some(&7));
        assert_eq!(draws(&mut b), [main + rolls + 1, trivial, map]);
        assert_eq!(b.random_trivial().uniform_with_weight(&[1.]), Some(0));
        assert_eq!(b.map_random().uniform_with_weight(&[1.]), Some(0));
        assert_eq!(draws(&mut b), [main + rolls + 1, trivial + 1, map + 1]);
    }
}

#[test]
fn a_miss_survives_discard_but_not_finish() {
    let (mut b, id) = owner();
    let a = install(
        &mut b,
        id,
        spec(attack::MeleeAttack {
            base: basic(),
            input_first: false,
        }),
    );
    b.overwrite_raw(id, Attribute::HitratePhysical, Fp::from(0), true);
    assert!(b.cast_direct(&a, None, true));
    assert!(b.ability(&a).missed);
    b.clean(&a);
    assert!(b.ability(&a).missed);
    assert!(b.cast_direct(&a, None, false));
    b.ability_mut(&a).on_finish = Some(Arc::new(|b, a, _, _| assert!(!b.ability(a).missed)));
    assert!(b.interrupt_ability(&a));
}

#[test]
fn the_input_is_not_the_trigger_list_and_a_standalone_hit_is_not_a_cast() {
    use crate::trace::Event;
    // D12/D54: attack.rs:74,487 handed the trigger list to the spell; no standalone settlement.
    let (mut b, id) = owner();
    let mut class = animated();
    class.source = TargetSource::Input;
    class.include = true;
    let a = install(&mut b, id, spec(class));
    assert!(!b.cast_at(&a, (0., 0.), None, false));
    assert!(b.ready(&a));
    assert!(b.cast_on(&a, Some(id), None, true));
    assert_eq!(b.ability(&a).cast.targets, [ObjectPtr::new(&b, id)]);
    b.interrupt_ability(&a);
    let taken = passive::TakenDamage {
        buffs: vec![grant("solo", 3)].into(),
        actions: ActionList::new(Vec::new()),
        include_self: true,
    };
    let mut s = spec(taken.clone());
    s.behaviours.push(probe());
    let solo = install(&mut b, id, s);
    heard(
        &mut b,
        id,
        &[
            (BuffEvent::AbilityCastOnTarget, 1),
            (BuffEvent::OutputAtkOrHeal, 2),
            (BuffEvent::AbilitySpellOn, 3),
        ],
        &[],
        &[],
    );
    let from = b.trace().unwrap().len();
    assert_eq!(costs(&mut b, |b| taken.trigger(b, &solo)), [1]);
    let uid = b.instance_uid(id);
    let mut rows = super::side_tests::events(&b).skip(from);
    assert!(
        matches!(rows.next(), Some(Event::Effect { uid: from, target, .. }) if [*from, *target] == [uid; 2])
    );
    assert!(matches!(rows.next(), Some(Event::BuffNew { key, .. }) if key == "solo"));
    assert!(matches!(rows.next(), Some(Event::BuffOn { buff: 1.., .. })));
    assert!(keys(&b, id).contains(&"solo"));
    let calls = b.behaviour::<Calls>(&solo, 0);
    assert_eq!((calls.targets, calls.spells, calls.finishes), (1, 0, 0));
    assert!(!b.ability(&solo).cast.active && b.ability(&solo).cooldown.ready());
}

#[test]
fn multi_refreshes_times_and_hands_out_one_projectile_action_list() {
    let (mut b, id) = owner();
    let ranged = shooter(basic(), arrow("projectile_arrow", 1., 5.));
    let a = install(
        &mut b,
        id,
        spec(attack::MultiAttack {
            base: Arc::new(ranged),
            additional: 0,
            delta: 0.1,
            events: false,
            first_actions: true,
            first_buffs: false,
            last_buffs: false,
            single_after_first: true,
            refresh_times: true,
            refresh_check: true,
            refresh_target: None,
            wait_attack: false,
            min_post: Fp::from(0),
        }),
    );
    b.assign_ability_board(&a, "times", BlackboardValue::Number(3.));
    b.cast_start(&a);
    assert!(b.shot_actions(&a, 0).is_some());
    assert!(b.shot_actions(&a, 0).is_none());
    assert!(!b.another_spell(&a, 1));
    let target = crate::engine::ObjectPtr::new(&b, id);
    b.ability_mut(&a).cast.input = Some(target);
    assert!(b.another_spell(&a, 2));
    assert_eq!(b.ability(&a).cast.targets, [target]);
    b.assign_ability_board(&a, "times", BlackboardValue::Number(1.));
    assert!(!b.another_spell(&a, 1));
    b.cast_start(&a);
    assert!(b.shot_actions(&a, 0).is_some());
}

#[test]
fn a_multi_attack_counts_once_and_scales_its_interval_before_rounding() {
    let (mut b, id) = owner();
    let mut base = basic();
    base.base.keys[0] = "multi".into();
    base.base.period = 0.6782609;
    let timeline = Arc::new(Timeline {
        name: Default::default(),
        duration: 1.,
        markers: Arc::default(),
    });
    Arc::make_mut(&mut b.unit_mut(id).clips).0.insert(
        "multi".into(),
        Arc::new(Animation {
            faces: [Some(timeline.clone()), Some(timeline), None],
            looping: false,
            speed: 1.,
            mounts: Default::default(),
        }),
    );
    let mut s = spec(attack::MultiAttack {
        base: Arc::new(attack::MeleeAttack {
            base,
            input_first: false,
        }),
        additional: 4,
        delta: 0.05,
        events: false,
        first_actions: false,
        first_buffs: false,
        last_buffs: false,
        single_after_first: false,
        refresh_times: false,
        refresh_check: false,
        refresh_target: None,
        wait_attack: true,
        min_post: Fp::from(0),
    });
    s.behaviours.push(Arc::new(EventCounter {
        event: AbilityEvent::SpellOn,
        alternate: false,
        maximum: 5,
        cost: 1,
        repeat: false,
        after_end: true,
        immediate: false,
        attack_finish: false,
        wait_period: false,
        recover_limit: Some(2),
    }));
    let a = install(&mut b, id, s);
    let n = b.behaviour_index::<Count>(&a).unwrap();
    let seen = Arc::new(Mutex::new(0));
    let count = seen.clone();
    let cb: Listener = Arc::new(move |_, _| *count.lock().unwrap() += 1);
    b.events.listen(BattleEvent::AmmoConsume, false, &cb);
    assert!(b.cast_direct(&a, None, false));
    for spells in 1..=5 {
        run_for(&mut b, 1);
        assert_eq!(b.ability(&a).cast.spells, spells);
    }
    assert_eq!(b.behaviour::<Count>(&a, n).used, 1);
    let mut data = assignment();
    Arc::make_mut(&mut data.board).put(
        "ammo_recover_limit_count",
        crate::engine::BlackboardValue::Number(1.),
    );
    b.give_ability(&a, id, &data);
    let counter = b.behaviour_mut::<Count>(&a, n);
    counter.used = 4;
    assert_eq!(counter.recover(3, false), 1);
    assert_eq!(counter.recover(3, false), 0);
    assert_eq!(counter.recover(2, true), 2);
    counter.discard(false);
    assert_eq!(counter.recover(1, true), 0);
    counter.reset();
    assert_eq!(b.behaviour::<Count>(&a, n).progress(), Fp::from(1));
    assert_eq!(*seen.lock().unwrap(), 1);
    assert_eq!(
        (Fp::from_float(0.05 * b.anim_scale(&a)) / b.delta_play_time_fp())
            .round()
            .as_int(),
        1
    );
}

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

/// The mode switch of skchr_kazema_2 interrupts the group and not its first child, which still hands over.
#[test]
fn a_child_of_an_interrupted_sequence_still_starts_the_next_one() {
    for (always_next, stop_if_idle, goes_on) in [
        (true, true, true),
        (false, false, true),
        (false, true, false),
    ] {
        let (mut b, id) = owner();
        let mut seq = sequence(always_next, stop_if_idle);
        seq.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
        let parts = b.make_abilities(id, &[spec(animated()), spec(animated()), seq]);
        let [first, second, parent] = &parts[..] else {
            unreachable!()
        };
        b.give_ability(parent, id, &assignment());
        b.attach_ability(parent, id, false);
        assert!(b.cast_direct(parent, None, true));
        assert!(b.interrupt_ability(parent));
        assert!(b.ability(first).cast.active && !b.ability(parent).cast.active);
        b.finish_cast(first, FinishReason::Normal, false);
        assert_eq!(b.ability(second).cast.active, goes_on);
        assert!(!b.ability(parent).cast.active);
    }
}

#[test]
fn sequence_follows_a_parallel_group_and_an_abnormal_end_stops_it_without_always_next() {
    let (mut b, id) = owner();
    let mut parallel = spec(group::Group {
        plan: Arc::new(group::Parallel {
            check_children: true,
            finish_all: false,
            main: None,
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: false,
        escape: false,
    });
    parallel.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
    let mut seq = sequence(false, false);
    seq.children = vec![(ComponentKey(2), None), (ComponentKey(3), None)];
    let parts = b.make_abilities(
        id,
        &[
            spec(animated()),
            spec(animated()),
            parallel,
            spec(animated()),
            seq,
        ],
    );
    let parent = &parts[4];
    b.give_ability(parent, id, &assignment());
    b.attach_ability(parent, id, false);
    let signal = |i: usize| b.ability(&parts[i]).signal.as_deref();
    assert_eq!(signal(0), Some("test.1.1"));
    assert_eq!(signal(1), Some("test.1.2"));
    assert_eq!(signal(3), Some("test.2"));
    assert!(b.unit(id).attached.ends_with(&[
        parent.clone(),
        parts[2].clone(),
        parts[0].clone(),
        parts[1].clone(),
        parts[3].clone()
    ]));
    assert_eq!(b.cooldown(parent), Fp::from(4));
    b.assign_ability_board(&parts[0], "isolated", BlackboardValue::Number(2.));
    assert_eq!(
        b.board(Some(&b.ability(&parts[1]).board)).int("isolated"),
        None
    );
    assert!(b.cast_direct(parent, None, true));
    assert!(b.ability(&parts[0]).cast.first && !b.ability(parent).cast.first);
    b.finish_cast(&parts[0], FinishReason::Normal, false);
    assert!(b.ability(&parts[2]).cast.active);
    b.finish_cast(&parts[1], FinishReason::TargetDead, false);
    assert_eq!(
        b.ability(parent).cast.reason,
        Some(FinishReason::TargetDead)
    );
    assert!(!b.ability(&parts[3]).cast.active);
    assert!(parts.iter().all(|a| b.ability(a).cooldown.ready()));
}

#[test]
fn mode_and_replacement_use_the_live_attachment_order_and_clamp_only_the_remainder() {
    // D09/D56/D57: unit.rs:556,599,609 used slot order and copied an uncapped remainder;
    // attack.rs:624 restored direction before the state restart.
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 3)]);
    let combat = &mut run.squad[0].combat;
    let key = ComponentKey(combat.abilities.len());
    combat.abilities.push(spec(passive::Passive));
    combat.commons.push(key);
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators()
            .any(|(id, _)| b.unit(id).located && b.alive(id))
    });
    let id = b.operators().next().unwrap().0;
    let unit = b.unit(id);
    let common = unit.commons.last().unwrap().clone();
    let attack = unit.modes[unit.mode].attack.as_ref().unwrap();
    let index_of = |a: &AbilityRef| unit.attached.iter().position(|v| v == a).unwrap();
    assert!(index_of(attack) < index_of(&common));
    let parts = b.make_abilities(
        id,
        &[
            spec(animated()),
            spec(animated()),
            spec(Animated {
                period: 1.,
                ..animated()
            }),
        ],
    );
    let a = &parts[0];
    let other = &parts[1];
    let mode = Mode {
        general_range: assignment().range,
        attack: Some(a.clone()),
        combat: Some(a.clone()),
        trigger: None,
        generals: Vec::new(),
        dynamics: Vec::new(),
        animations: Arc::default(),
    };
    let index = b.unit(id).modes.len();
    b.unit_mut(id).modes.push(mode);
    b.assign_mode(id, index, &assignment(), [None, None]);
    let direction = b.unit(id).direction;
    let seen = Arc::new(Mutex::new(false));
    let check = seen.clone();
    let cb: Listener = Arc::new(move |b, _| {
        *check.lock().unwrap() = true;
        b.set_direction(id, (direction + 1) % 4);
    });
    // Only the notification from the mode itself should turn the unit, not the turn back.
    b.events.listen(BattleEvent::RangeChanged, true, &cb);
    assert!(b.switch_ability_mode(id, index, false, false, false));
    assert!(*seen.lock().unwrap());
    assert_eq!(b.unit(id).direction, direction);
    assert!(b.unit(id).attached.ends_with(&[common, a.clone()]));
    assert!(!b.switch_ability_mode(id, index, false, false, false));
    b.give_ability(other, id, &assignment());
    b.register_replacement(
        id,
        Replaced {
            by: crate::entity::Registrant::Talent(0),
            cancel_on_miss: false,
            ability: other.clone(),
            trigger: None,
        },
    );
    assert_eq!(b.channel(id, Channel::Attack).as_ref(), Some(other));
    b.update_cooldown(other, Fp::from(5), true, false);
    let next = &parts[2];
    b.give_ability(next, id, &assignment());
    b.register_replacement(
        id,
        Replaced {
            by: crate::entity::Registrant::Talent(1),
            cancel_on_miss: false,
            ability: next.clone(),
            trigger: None,
        },
    );
    assert!(!b.ability(other).attached);
    assert_eq!(b.channel(id, Channel::Attack).as_ref(), Some(next));
    let timer = b.ability(next).cooldown;
    assert_eq!((timer.period, timer.remaining), (Fp::from(1), Fp::from(1)));
    assert_eq!(b.ability(a).cooldown.remaining, Fp::from(2));
    b.update_cooldown(next, Fp::from(5), true, false);
    assert!(!b.unregister_replacement(id, a));
    assert!(b.unregister_replacement(id, next));
    let timer = b.ability(a).cooldown;
    assert_eq!((timer.period, timer.remaining), (Fp::from(2), Fp::from(2)));
    assert!(!b.ability(other).attached);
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
#[test]
fn the_skill_can_replace_or_veto_the_attack_before_the_global_event() {
    // D55: attack.rs:123 retained the original channel and target across notifications.
    let (mut b, id) = owner();
    let a = b.make_abilities(id, &[spec(animated())]).pop().unwrap();
    b.give_ability(&a, id, &assignment());
    let log = Arc::new(Mutex::new(Vec::new()));
    let heard = log.clone();
    let listener: Listener = Arc::new(move |_, _| heard.lock().unwrap().push("event"));
    b.events
        .listen(BattleEvent::CharacterAtkOrCbt, false, &listener);
    for veto in [true, false] {
        b.unit_mut(id).attack_hooks.skill = Some(Arc::new(SwitchAttack {
            next: a.clone(),
            log: log.clone(),
            veto,
        }));
        assert_eq!(b.start_channel(id, Channel::Attack, false), !veto);
        assert_eq!(b.ability(&a).cast.active, !veto);
    }
    b.interrupt_ability(&a);
    assert_eq!(*log.lock().unwrap(), ["skill", "skill", "event", "after"]);
}

#[test]
fn multiple_colliders_only_notify_on_zero_crossings() {
    let (b, id) = owner();
    let a = b.channel(id, Channel::Attack).unwrap();
    let range = b.unit(id).ranges.first().unwrap().clone();
    let mut watch = Contacts::new(Toucher::Aura(a, range), 0);
    let notifies = [true, true, false, false].map(|entered| watch.count(1, entered));
    assert_eq!(notifies, [true, false, false, true]);
    assert!(watch.inside.is_empty());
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

#[test]
fn a_hidden_enemy_has_no_aura_contact_until_its_object_is_active() {
    let (mut b, a, [one, ..]) = aura_crowd(false);
    let range = b.ability(&a).collider.clone().unwrap();
    b.ranges.get_mut(&range).shapes = vec![crate::engine::Shape::Circle {
        center: (0., 0.),
        radius: 2.,
    }];
    for on in [false, true, false] {
        b.show_object(one, on);
        b.simulate_physics(b.delta_play_time());
        assert_eq!(keys(&b, one).contains(&"aura"), on);
    }
}

#[test]
fn aura_real_check_keeps_dead_and_recycled_slots_until_detach() {
    let (mut b, a, [one, two, three]) = aura_crowd(true);
    b.contact(&a, one, true);
    b.contact(&a, two, true);
    let expected = [two, three].map(|id| b.instance_uid(id));
    b.unit_mut(one).hp = Fp::from(0);
    let off = [false, true].map(|recycle| {
        let mut b = b.clone();
        if recycle {
            b.recycle_unit(one);
        }
        let at = b.trace().unwrap().len();
        for _ in 0..10 {
            b.tick_ability(&a, b.delta_play_time_fp());
        }
        b.contact(&a, three, true);
        b.detach_ability(&a);
        aura_off(&b, at)
    });
    assert_eq!(off, [expected; 2]);
}

#[test]
fn a_recipient_leaving_during_aura_detach_invalidates_the_enumerator() {
    let leave = super::buff_group_tests::looks("leave", BuffEvent::BuffDisable, |b, own| {
        let by = b.buff_ability(own).unwrap();
        b.contact(by.lock(b).unwrap(), own.target, false);
    });
    let mut grants = aura_grants();
    grants.buffs = Arc::new([leave.data]);
    let (mut b, a, [one, ..]) = aura_crowd_with(false, grants);
    let uid = b.instance_uid(b.ability_owner(&a));
    b.contact(&a, one, true);
    b.detach_ability(&a);
    b.assert_enumeration_error("AuraAbility.DoDetach", uid);
}

/// 307097C enumerates the dictionary itself, not the order of the last contacts.
#[test]
fn aura_recipient_slots_are_reused_last_freed_first() {
    let (mut b, a, [one, two, three]) = aura_crowd(false);
    for id in [one, two, three] {
        b.contact(&a, id, true);
    }
    let detach = |mut b: BattleController| {
        let at = b.trace().unwrap().len();
        b.detach_ability(&a);
        aura_off(&b, at)
    };
    let [x, y, z] = [one, two, three].map(|id| b.instance_uid(id));
    assert_eq!(detach(b.clone()), [x, y, z]);
    for entered in [false, true] {
        for id in [one, two] {
            b.contact(&a, id, entered);
        }
    }
    assert_eq!(detach(b), [y, x, z]);
}

#[test]
fn owner_contact_replaces_only_the_aura_grant_tracked_for_exit() {
    use super::talent_tests::keyed;
    for (real_check, random) in [(false, false), (true, false), (false, true)] {
        let (mut b, id) = owner();
        let mut grants = aura_grants();
        grants.own = aura::SelfOption::Include;
        let aura = aura::Aura {
            grants,
            leave: true,
            once: false,
            fake_death: false,
            real_check,
        };
        let mut s = if random {
            spec(aura::Random { aura, most: 1 })
        } else {
            spec(aura)
        };
        s.range = Some(crate::entity::RangeId(0));
        let full = b.unit(id).max_hp();
        b.unit_mut(id).hp = full - Fp::from(1);
        let a = install(&mut b, id, s);
        let first = keyed(&b, id, "aura");
        assert_eq!(first.len(), 1);
        b.contact(&a, id, true);
        let both = keyed(&b, id, "aura");
        assert_eq!(both.len(), if random { 1 } else { 2 });
        for _ in 0..10 {
            b.tick_ability(&a, b.delta_play_time_fp());
        }
        assert_eq!(keyed(&b, id, "aura"), both);
        b.contact(&a, id, false);
        assert_eq!(keyed(&b, id, "aura"), if random { vec![] } else { first });
    }
}

#[test]
fn aura_retries_only_rejections_and_real_check_revokes_at_the_next_tenth_tick() {
    // D17: buff.rs:326 recorded a rejected target permanently.
    let (mut b, id) = owner();
    let full = b.unit(id).max_hp();
    b.unit_mut(id).hp = full;
    for real_check in [false, true] {
        let mut s = spec(aura::Aura {
            grants: aura_grants(),
            leave: true,
            once: false,
            fake_death: false,
            real_check,
        });
        s.range = Some(crate::entity::RangeId(0));
        let a = install(&mut b, id, s);
        b.contact(&a, id, true);
        assert!(!keys(&b, id).contains(&"aura"));
        b.unit_mut(id).hp = full - Fp::from(1);
        for _ in 0..9 {
            b.tick_ability(&a, b.delta_play_time_fp());
        }
        assert!(!keys(&b, id).contains(&"aura"));
        let mut left = b.clone();
        left.contact(&a, id, false);
        left.tick_ability(&a, left.delta_play_time_fp());
        assert!(!keys(&left, id).contains(&"aura"));
        b.tick_ability(&a, b.delta_play_time_fp());
        assert!(keys(&b, id).contains(&"aura"));
        b.unit_mut(id).hp = full;
        for _ in 0..10 {
            b.tick_ability(&a, b.delta_play_time_fp());
        }
        assert_eq!(keys(&b, id).contains(&"aura"), !real_check);
        b.contact(&a, id, false);
        b.unit_mut(id).hp = full - Fp::from(1);
        b.contact(&a, id, true);
        assert!(keys(&b, id).contains(&"aura"));
        b.detach_ability(&a);
        assert!(!keys(&b, id).contains(&"aura"));
        b.unit_mut(id).hp = full;
    }
}

#[test]
fn a_common_attack_reports_output_once_per_cast_and_once_per_spell() {
    // D54: attack.rs:511 suppressed both events for every common ability.
    let (mut b, id) = owner();
    let a = install(
        &mut b,
        id,
        spec(attack::MeleeAttack {
            base: basic(),
            input_first: false,
        }),
    );
    b.unit_mut(id).commons.push(a.clone());
    heard(
        &mut b,
        id,
        &[
            (BuffEvent::OutputAtkOrHeal, 1),
            (BuffEvent::OutputAtkOrHealEachSpell, 2),
        ],
        &[],
        &[],
    );
    assert!(b.cast_direct(&a, None, false));
    assert_eq!(costs(&mut b, |b| run_for(b, 1)), [1, 2]);
    assert_eq!(costs(&mut b, |b| assert!(b.spell(&a))), [2]);
}

#[test]
fn global_aura_rechecks_only_when_the_timer_fires_and_forgets_all_listeners() {
    let (mut b, id) = owner();
    let hp = b.unit(id).max_hp();
    b.unit_mut(id).hp = hp - Fp::from(1);
    let a = install(
        &mut b,
        id,
        spec(aura::GlobalAura {
            grants: aura_grants(),
            interval: Some(Fp::from(2)),
            only_initial: false,
            listen_reborn: true,
            remove_first: false,
            durable: false,
            disappear: false,
            by_key: false,
            include_reborn: false,
            exclude_reborn: false,
        }),
    );
    assert!(keys(&b, id).contains(&"aura"));
    b.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
    assert_eq!(keys(&b, id).iter().filter(|&&key| key == "aura").count(), 1);
    b.unit_mut(id).hp = hp;
    b.tick_ability(&a, Fp::from(1));
    assert!(!keys(&b, id).contains(&"aura"));
    b.unit_mut(id).hp = hp - Fp::from(1);
    // 30803D4 takes Update's return value even when isReady is true one frame earlier.
    let mut fork = b.clone();
    for _ in 0..60 {
        fork.tick_ability(&a, crate::engine::FIXED_DELTA_TIME_FP);
    }
    assert!(!keys(&fork, id).contains(&"aura"));
    fork.tick_ability(&a, crate::engine::FIXED_DELTA_TIME_FP);
    assert!(keys(&fork, id).contains(&"aura"));
    b.tick_ability(&a, Fp::from(1));
    assert!(!keys(&b, id).contains(&"aura"));
    b.tick_ability(&a, Fp::from(1));
    assert!(keys(&b, id).contains(&"aura"));
    b.detach_ability(&a);
    b.unit_mut(id).hp = hp - Fp::from(1);
    b.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
    assert!(!keys(&b, id).contains(&"aura"));
    b.attach_ability(&a, id, false);
    b.emit(BattleEvent::RallypointDead, id, Arg::Nothing);
    assert!(keys(&b, id).contains(&"aura"));
}

#[test]
fn death_clears_the_last_attached_aura_first() {
    use crate::trace::Event;
    let (mut b, id) = owner();
    let first = b.unit(id).aura_attachments;
    for _ in 0..2 {
        let mut s = spec(aura::Aura {
            grants: aura_grants(),
            leave: true,
            once: false,
            fake_death: false,
            real_check: false,
        });
        s.range = Some(crate::entity::RangeId(0));
        install(&mut b, id, s);
    }
    let range = b.unit(id).ranges[0].clone();
    b.ranges.get_mut(&range).shapes = vec![crate::engine::Shape::Circle {
        center: (0., 0.),
        radius: 0.5,
    }];
    b.simulate_physics(b.delta_play_time());
    assert_eq!(b.aura_rows(id).len(), 2);
    let at = b.trace().unwrap().len();
    b.suicide(id, false, true);
    let cleared: Vec<_> = b.trace().unwrap()[at..]
        .iter()
        .filter_map(|row| match row.event {
            Event::TouchClear { index, .. } => Some(index),
            _ => None,
        })
        .collect();
    assert_eq!(cleared, [first + 1, first]);
}

#[test]
fn a_contact_callback_is_visible_to_the_next_aura_in_the_same_physics_step() {
    // D36: buff.rs:326 searched only one grant per operator; the second enter must see the first.
    #[derive(Debug)]
    struct HasFirst;
    impl ValidatorClass for HasFirst {
        fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
            keys(b, id).contains(&"first")
        }
    }
    let (mut b, id) = owner();
    b.unit_mut(id).hp = b.unit(id).max_hp() - Fp::from(1);
    for key in ["first", "second"] {
        let mut grants = aura_grants();
        grants.buffs = vec![grant(key, 3)].into();
        if key == "second" {
            grants.check.class = Arc::new(HasFirst);
        }
        let mut s = spec(aura::Aura {
            grants,
            leave: true,
            once: false,
            fake_death: false,
            real_check: false,
        });
        s.range = Some(crate::entity::RangeId(0));
        install(&mut b, id, s);
    }
    let range = b.unit(id).ranges[0].clone();
    b.ranges.get_mut(&range).shapes = vec![crate::engine::Shape::Circle {
        center: (0., 0.),
        radius: 0.5,
    }];
    assert!(!keys(&b, id).contains(&"first"));
    b.simulate_physics(b.delta_play_time());
    assert!(keys(&b, id).contains(&"second"));
}

#[test]
fn a_contact_sees_simulated_motion_before_the_rounded_writeback() {
    // D36: Simulate 26D9650 precedes OnAfterPhysicSimulate 2B98950.
    #[derive(Debug)]
    struct Observe(InstanceId, Arc<Mutex<Option<(f32, f32)>>>);
    impl ValidatorClass for Observe {
        fn validates(&self, b: &BattleController, _: InstanceId) -> bool {
            *self.1.lock().unwrap() = Some(b.enemy(self.0).map_position());
            true
        }
    }
    let (mut b, id) = owner();
    advance_until(&mut b, |b| b.enemies().any(|(id, _)| b.alive(id)));
    let enemy = b.enemies().find(|(id, _)| b.alive(*id)).unwrap().0;
    b.knock_back(enemy, (1., 0.), super::push_tests::FORCES[5], true);
    let before = b.enemy(enemy).map_position();
    let seen = Arc::new(Mutex::new(None));
    let mut grants = aura_grants();
    grants.check.class = Arc::new(Observe(enemy, seen.clone()));
    let mut s = spec(aura::Aura {
        grants,
        leave: true,
        once: false,
        fake_death: false,
        real_check: false,
    });
    s.range = Some(crate::entity::RangeId(0));
    install(&mut b, id, s);
    let range = b.unit(id).ranges[0].clone();
    b.ranges.get_mut(&range).shapes = vec![crate::engine::Shape::Circle {
        center: (0., 0.),
        radius: 0.5,
    }];
    b.simulate_physics(b.delta_play_time());
    let during = seen.lock().unwrap().unwrap();
    let after = b.enemy(enemy).map_position();
    assert_ne!(before, during);
    assert_ne!(during, after);
    assert_eq!(crate::math::round4(during.0), crate::math::round4(after.0));
}

#[test]
fn loop_group_increments_before_picking_and_selectable_does_not_fall_through() {
    let (mut b, id) = owner();
    let mut looping = spec(group::Group {
        plan: Arc::new(group::Random {
            index: 0,
            draw: group::Draw::Loop,
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: false,
        escape: false,
    });
    looping.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
    let parts = b.make_abilities(id, &[spec(animated()), spec(animated()), looping]);
    let a = &parts[2];
    b.give_ability(a, id, &assignment());
    b.attach_ability(a, id, false);
    assert!(b.cast_direct(a, None, true));
    assert!(b.ability(&parts[1]).cast.active && !b.ability(&parts[0]).cast.active);
    b.interrupt_ability(a);
    assert!(b.ability(&parts[1]).cast.active);
    b.detach_ability(a);
    for current_only in [false, true] {
        let slots = (0..2)
            .map(|_| group::Selection {
                input: false,
                trigger_direct: false,
            })
            .collect();
        let plan = group::Selectable {
            burst: None,
            slots,
            index: 0,
            sequential: true,
            first_changed: false,
            follow: true,
            reset: false,
            reset_cd: false,
            extend: false,
            check_always: false,
            sub_precast: false,
            current_only,
            escape_index: None,
        };
        let mut choose = spec(group::Group {
            plan: Arc::new(plan),
            speed: false,
            after_attach: false,
            clear: true,
            interrupt: true,
            escape: false,
        });
        choose.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
        let parts = b.make_abilities(id, &[spec(animated()), spec(animated()), choose]);
        let a = &parts[2];
        b.give_ability(a, id, &assignment());
        b.attach_ability(a, id, false);
        b.reset_cooldown(&parts[0], true);
        assert!(!b.cast_direct(a, None, false));
        assert!(b.ready(&parts[1]) && b.ready(a));
        b.reset_cooldown(&parts[0], false);
        b.assign_ability_board(a, "test", BlackboardValue::Number(7.));
        for child in &parts[..2] {
            assert_eq!(b.board(Some(&b.ability(child).board)).int("test"), Some(7));
        }
        let reset = Arc::new(Mutex::new(None));
        let observed = reset.clone();
        assert!(b.cast_direct(
            a,
            Some(Arc::new(
                move |_, _, _, flag| *observed.lock().unwrap() = Some(flag)
            )),
            false
        ));
        assert!(b.ability(&parts[0]).cast.active);
        assert!(b.at_precast(a));
        b.attack_time_changed(a, Fp::from(10));
        assert_eq!(b.cooldown(a), Fp::from(2));
        b.finish_cast(&parts[0], FinishReason::TargetDead, true);
        // 30AB6B4, 30AC658: in a row, the current one is already the next, and that is not the one that ended.
        assert_eq!(*reset.lock().unwrap(), (!current_only).then_some(true));
        assert_eq!(b.ability(a).cast.active, current_only);
        assert!(!b.ready(a));
        assert!(!b.ability(&parts[0]).cast.active);
    }
}

#[test]
fn a_combat_only_operator_waits_for_readiness_and_uses_its_blockee() {
    let (mut b, id) = owner();
    advance_until(&mut b, |b| b.enemies().any(|(i, _)| b.alive(i)));
    let enemy = b.enemies().find(|(i, _)| b.alive(*i)).unwrap().0;
    let mut action = animated();
    action.source = TargetSource::Input;
    action.include = true;
    let combat = install(&mut b, id, spec(action));
    let index = b.unit(id).mode;
    let mode = &mut b.unit_mut(id).modes[index];
    mode.attack = None;
    mode.trigger = None;
    mode.combat = Some(combat.clone());
    b.hold(id, &[enemy]);
    b.reset_cooldown(&combat, true);
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(b.character(id).state(), crate::entity::Character::COMBAT);
    assert!(!b.ability(&combat).cast.active);
    b.reset_cooldown(&combat, false);
    b.tick_state(id, b.delta_play_time_fp());
    assert!(b.ability(&combat).cast.active);
    assert_eq!(b.input_target(&combat), Some(enemy));
    b.hold(id, &[]);
    b.interrupt_ability(&combat);
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(b.character(id).state(), crate::entity::Character::IDLE);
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

#[test]
fn combat_skips_an_invincible_blockee_without_unblocking_it() {
    use crate::entity::{Flag, Provider};
    let (mut b, id, _) = blocking_operator();
    let first = b.combat_target(id).unwrap();
    b.give_flags(first, Provider::State, &[Flag::Invincible], true);
    assert_eq!(b.combat_target(id), None);
    assert_eq!(b.blocked_by(id), [first]);
    b.give_flags(first, Provider::State, &[Flag::Invincible], false);
    assert_eq!(b.combat_target(id), Some(first));
}

#[test]
fn combat_passes_the_target_it_had_before_the_attack_hook() {
    let (mut b, id, _) = blocking_operator();
    let target = b.combat_target(id).unwrap();
    let mut action = animated();
    action.source = TargetSource::Input;
    action.include = true;
    let combat = install(&mut b, id, spec(action));
    b.unit_mut(id).modes[0].combat = Some(combat.clone());
    let release: Listener = Arc::new(move |b, _| b.hold(id, &[]));
    b.events
        .listen(BattleEvent::CharacterAtkOrCbt, false, &release);
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(b.combat_target(id), None);
    assert_eq!(b.input_target(&combat), Some(target));
}

#[test]
fn combat_veto_does_not_wait_for_the_interrupted_attack_to_escape() {
    let (mut b, id, combat) = blocking_operator();
    let mut attack = animated();
    attack.escape = Fp::from(2);
    b.unit_mut(id).modes[0].attack = Some(install(&mut b, id, spec(attack)));
    assert!(b.start_channel(id, Channel::Attack, true));
    b.interrupt_channel(id, Channel::Attack);
    let log = Arc::default();
    b.unit_mut(id).attack_hooks.skill = Some(Arc::new(SwitchAttack {
        next: combat,
        log: Arc::clone(&log),
        veto: true,
    }));
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(*log.lock().unwrap(), ["skill"]);
    assert_eq!(b.character(id).state(), crate::entity::Character::IDLE);

    b.unit_mut(id).escape[Channel::Combat as usize] = b.fixed_play_time() + Fp::from(1);
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(*log.lock().unwrap(), ["skill", "skill"]);
    assert_eq!(b.character(id).state(), crate::entity::Character::COMBAT);
}

#[test]
fn combat_disarm_interrupts_and_reenters_each_tick_while_blocking() {
    use crate::entity::{Character, Flag, Provider};
    use crate::trace::Event;

    let (mut b, id, _) = blocking_operator();
    b.tick_state(id, b.delta_play_time_fp());
    assert!(b.casting_channel(id, Channel::Combat));
    b.give_flags(id, Provider::State, &[Flag::ForceDisarmed], true);
    let start = b.trace().unwrap().len();
    for _ in 0..2 {
        b.tick_state(id, b.delta_play_time_fp());
        assert_eq!(b.character(id).state(), Character::IDLE);
    }
    let changes = b.trace().unwrap()[start..]
        .iter()
        .filter_map(|r| match r.event {
            Event::UnitState { from, to, .. } => Some((from, to)),
            _ => None,
        });
    assert_eq!(changes.collect::<Vec<_>>(), [(3, 1), (1, 3), (3, 1)]);
}

#[test]
fn a_runtime_dynamic_is_registered_before_attach_and_removed_by_alias() {
    let (mut b, id) = owner();
    let mut data = assignment();
    let board = Arc::make_mut(&mut data.board);
    board.put("alias", BlackboardValue::String("temporary".into()));
    board.put("range_radius", BlackboardValue::Number(3.5));
    board.put("DYNAMIC_ABILITY_AT_ROOT", BlackboardValue::Number(1.));
    b.register_dynamic(id, "common".into(), &data, false, |b, _| {
        b.make_abilities(id, &[spec(passive::Passive)]).pop()
    });
    let dynamic = b.unit(id).dynamics.last().unwrap();
    assert_eq!(dynamic.name.as_ref(), "common");
    assert_eq!(dynamic.data.range.radius, 3.5);
    let a = dynamic.ability.clone();
    let mut extra = Blackboard::default();
    extra.put("extra", BlackboardValue::Number(3.));
    b.update_board(&a, &extra);
    let board = b.board(Some(&b.ability(&a).board));
    assert_eq!(board.int("extra"), Some(3));
    assert_eq!(board.text("alias"), Some("temporary"));
    assert!(b.ability(&a).attached);
    assert_eq!(b.named_ability(id, "ability"), Some(a.clone()));
    assert!(b.named_ability(id, "temporary").is_none());
    b.register_dynamic(id, "common".into(), &data, true, |b, _| {
        b.make_abilities(id, &[spec(passive::Passive)]).pop()
    });
    let second = b.unit(id).dynamics.last().unwrap().ability.clone();
    assert_ne!(a, second);
    b.remove_dynamic(id, |key, _, _| key == &second);
    assert!(!b.ability(&second).attached && b.ability(&a).attached);
    b.remove_dynamic(id, |_, _, alias| alias == Some("temporary"));
    assert!(!b.ability(&a).attached);
    assert!(b.unit(id).dynamics.iter().all(|d| d.ability != a));
}

#[test]
fn a_heal_and_its_element_node_use_independent_scales() {
    use crate::parts::ability::heal::Heal;
    let (mut b, id) = owner();
    let heal = Heal {
        base: animated(),
        hp_ratio: false,
        continuous: false,
        ignore_free: false,
        no_node: false,
        ep: true,
        scale_ep: true,
        force_cached: false,
    };
    let a = b.make_abilities(id, &[spec(heal)]).pop().unwrap();
    let mut data = assignment();
    Arc::make_mut(&mut data.board).put("heal_scale", BlackboardValue::Number(2.));
    b.give_ability(&a, id, &data);
    b.attach_ability(&a, id, false);
    let original = Heal::main_node(&b, &a).unwrap();
    assert_eq!(b.hit_state(&original).scale, Fp::from(2));
    assert!(b.damage_node(&a).is_none());
    assert_eq!(b.purpose(&a) & 3, 2);
    // Both ways count from what the data gave, and never from each other.
    let times = crate::engine::projectile::Scaling {
        overwrite: false,
        ..OVER
    };
    for (how, expected) in [(times, 6), (OVER, 3), (times, 6)] {
        assert_eq!(b.scale_shot(&a, Fp::from(3), how), Some(Fp::from(2)));
        let next = Heal::main_node(&b, &a).unwrap();
        assert_ne!(original, next);
        assert_eq!(b.hit_state(&next).scale, Fp::from(expected));
        assert_eq!(b.hit_state(&original).scale, Fp::from(2));
    }
    let actions = b.event_actions(&a, AbilityEvent::SpellOn).unwrap();
    assert_eq!(actions.nodes().count(), 3);
}

#[test]
fn the_block_checker_ends_released_targets_backwards_but_detaches_forwards() {
    let (mut b, id) = super::buff_tests::crowd();
    let checker = crate::parts::checker::Blocked {
        min: 1,
        max: -1,
        use_min: true,
        buffs: vec![grant("held", 4)].into(),
    };
    let toggle = crate::parts::ability::toggle::Toggle {
        checker: Arc::new(checker),
        inverse: false,
        off_on_detach: true,
        unmanaged: Arc::default(),
        off: Arc::default(),
    };
    let a = install(&mut b, id, spec(toggle));
    let mut held = b.blockee_uids(id);
    let at = b.trace().unwrap().len();
    let mut detached = b.clone();
    detached.detach_ability(&a);
    assert_eq!(aura_off(&detached, at), held);
    b.clear_blockees(id);
    held.reverse();
    assert_eq!(aura_off(&b, at), held);
}

#[test]
fn the_block_checker_uses_the_board_bound_and_changes_which_passives_are_owned() {
    use crate::parts::ability::toggle::Toggle;
    use crate::parts::checker::Blocked;
    let (mut b, id) = owner();
    let checker = Blocked {
        min: 2,
        max: -1,
        use_min: true,
        buffs: Arc::default(),
    };
    let mut s = spec(Toggle {
        checker: Arc::new(checker),
        inverse: false,
        off_on_detach: true,
        unmanaged: vec![grant("unmanaged", 4)].into(),
        off: vec![grant("off", 4)].into(),
    });
    Arc::make_mut(&mut s.meta).passive = vec![grant("on", 4)].into();
    let a = b.make_abilities(id, &[s]).pop().unwrap();
    let mut data = assignment();
    Arc::make_mut(&mut data.board).put("cnt", BlackboardValue::Number(1.));
    b.give_ability(&a, id, &data);
    b.attach_ability(&a, id, false);
    assert!(keys(&b, id).contains(&"off"));
    advance_until(&mut b, |b| !b.blocked_by(id).is_empty());
    b.tick_ability(&a, b.delta_play_time_fp());
    assert!(keys(&b, id).contains(&"on"));
    assert!(!keys(&b, id).contains(&"off"));
    b.detach_ability(&a);
    assert!(!keys(&b, id).contains(&"on"));
    assert!(!keys(&b, id).contains(&"off"));
    assert!(keys(&b, id).contains(&"unmanaged"));
}

#[test]
fn first_succeed_tries_the_next_ready_child_when_the_first_has_no_target() {
    let (mut b, id) = owner();
    let mut first = animated();
    first.source = TargetSource::Point;
    let mut second = animated();
    second.period = 3.;
    let mut parent = spec(group::Group {
        plan: Arc::new(group::FirstSucceed {
            index: 0,
            follow: true,
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: true,
        escape: false,
    });
    parent.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
    let parts = b.make_abilities(id, &[spec(first), spec(second), parent]);
    let a = &parts[2];
    b.give_ability(a, id, &assignment());
    b.attach_ability(a, id, false);
    assert_eq!(b.cooldown(a), Fp::from(2));
    assert!(b.cast_direct(a, None, false));
    assert!(b.ready(&parts[0]));
    assert!(b.affecting(&parts[1]));
    assert_eq!(b.cooldown(a), Fp::from(3));
    assert!(b.at_precast(a));
    b.interrupt_ability(a);
    assert!(b.ready(&parts[1]));
}

/// 268ABBC, 268E3C4: a group that has no rule of its own is before its spell as long as it lasts, so the loss
/// of the target makes it ready before its owner hears of it.
#[test]
fn a_group_that_loses_its_target_is_ready_when_its_owner_hears_of_it() {
    fn over(plan: impl group::Plan) -> AbilitySpec {
        let mut parent = spec(group::Group {
            plan: Arc::new(plan),
            speed: false,
            after_attach: false,
            clear: true,
            interrupt: true,
            escape: false,
        });
        parent.children = vec![(ComponentKey(0), None)];
        parent
    }
    let random = |draw| over(group::Random { index: 0, draw });
    let first = group::FirstSucceed {
        index: 0,
        follow: true,
    };
    for parent in [
        random(group::Draw::Loop),
        random(group::Draw::Different),
        over(first),
    ] {
        for (reason, ready) in [
            (FinishReason::TargetDead, true),
            (FinishReason::Normal, false),
        ] {
            let (mut b, id) = owner();
            let parts = b.make_abilities(id, &[spec(animated()), parent.clone()]);
            let a = &parts[1];
            b.give_ability(a, id, &assignment());
            b.attach_ability(a, id, false);
            let heard = Arc::new(Mutex::new(None));
            let own = heard.clone();
            assert!(b.cast_direct(
                a,
                Some(Arc::new(
                    move |b, a, _, _| *own.lock().unwrap() = Some(b.ready(a))
                )),
                false
            ));
            assert!(!b.ready(a));
            b.finish_cast(&parts[0], reason, false);
            assert_eq!(*heard.lock().unwrap(), Some(ready), "{parent:?} {reason:?}");
        }
    }
}

#[test]
fn no_selector_does_not_make_the_owner_a_target() {
    let (mut b, id) = owner();
    let mut class = animated();
    class.source = TargetSource::Owner;
    class.include = true;
    let a = install(&mut b, id, spec(class.clone()));
    assert!(!b.update_targets(&a, true));
    assert!(b.ability(&a).cast.targets.is_empty());
    class.empty = true;
    class.include = false;
    let a = install(&mut b, id, spec(class));
    assert!(b.update_targets(&a, true));
    assert!(b.ability(&a).cast.targets.is_empty());
    let from = b.trace().unwrap().len();
    b.cast_on_target(&a, None, &Default::default());
    let rows = b.trace().unwrap()[from..].iter().map(|r| &r.event);
    let nobody = crate::trace::Event::Effect {
        uid: b.instance_uid(id),
        class: b.ability(&a).name.into(),
        target: 0,
    };
    assert_eq!(rows.collect::<Vec<_>>(), [&nobody]);
}

#[test]
fn during_consumes_only_one_start_and_rearms_after_end() {
    let (mut b, id) = owner();
    let mut s = spec(animated());
    s.behaviours
        .push(Arc::new(crate::parts::behaviour::buff::During {
            buffs: vec![grant("during", 4)].into(),
            start: AbilityEvent::SpellOn,
            end: AbilityEvent::SpellEnd,
            force: true,
        }));
    let a = install(&mut b, id, s);
    for end in [
        AbilityEvent::SpellEnd,
        AbilityEvent::CastEnd,
        AbilityEvent::Detached,
    ] {
        b.ability_event(&a, AbilityEvent::SpellOn);
        let first = super::talent_tests::uids(&b, id);
        b.ability_event(&a, AbilityEvent::SpellOn);
        assert_eq!(first, super::talent_tests::uids(&b, id));
        assert!(keys(&b, id).contains(&"during"));
        b.ability_event(&a, end);
        assert!(!keys(&b, id).contains(&"during"));
    }
}

#[test]
fn stripped_duration_uses_the_second_output_even_on_a_miss() {
    let mut data = grant("test", 1);
    Arc::make_mut(&mut data).strips = true;
    let mut board = Blackboard::default();
    board.put("duration", BlackboardValue::Number(7.));
    let mut extra = Blackboard::default();
    assert_eq!(data.join_boards(&board, None).number("duration"), Some(7.));
    assert_eq!(
        data.join_boards(&board, Some(&extra)).number("duration"),
        Some(0.)
    );
    extra.put("duration", BlackboardValue::Number(3.));
    assert_eq!(
        data.join_boards(&board, Some(&extra)).number("duration"),
        Some(3.)
    );
}

#[test]
fn owner_death_during_settlement_reports_output_but_does_not_count_a_spell() {
    #[derive(Debug)]
    struct KillOwner;
    impl BehaviourClass for KillOwner {
        fn cast_on_target(
            &self,
            b: &mut BattleController,
            a: &AbilityRef,
            _: usize,
            _: Option<InstanceId>,
        ) {
            let id = b.ability_owner(a);
            b.unit_mut(id).hp = Fp::from(0);
        }
        fn event(&self, _: &mut BattleController, _: &AbilityRef, _: usize, event: AbilityEvent) {
            assert_ne!(event, AbilityEvent::SpellEnd);
        }
    }
    let (mut b, id) = owner();
    let mut class = animated();
    class.source = TargetSource::Input;
    class.include = true;
    let mut s = spec(class);
    Arc::make_mut(&mut s.meta).force_harm = true;
    s.behaviours.push(Arc::new(KillOwner));
    let a = install(&mut b, id, s);
    heard(
        &mut b,
        id,
        &[
            (BuffEvent::OutputAtkOrHeal, 1),
            (BuffEvent::OutputAtkOrHealEachSpell, 2),
        ],
        &[],
        &[],
    );
    assert!(b.cast_on(&a, Some(id), None, false));
    assert_eq!(costs(&mut b, |b| run_for(b, 1)), [1, 2]);
    assert_eq!(b.ability(&a).cast.reason, Some(FinishReason::OwnerDead));
    assert_eq!(b.ability(&a).cast.spells, 0);
}

/// 302C2F8 and 302C320 give one callback to the charge group of Veen, whose cast has no length, and to the
/// attack; 30AC658 tells them apart.
#[test]
fn a_group_waits_for_the_attack_beside_a_charge_group() {
    let mut party = super::ability_tests::input(&[("char_4226_veen", 1, (4, 5), 1)]);
    let m = &mut party.squad[0];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 60, 0, 7);
    let (data, prefabs) = &*super::side_tests::DATA;
    let mut run = crate::stage::Run::load(data, "main_00-01", prefabs, &party).unwrap();
    run.initial = run.cap;
    let mut b = super::side_tests::start(run);
    super::skill_tests::run_to(&mut b, 2);
    let id = super::skill_tests::only(&b);
    let store = b.own_trait_ability(id).unwrap();
    let groups = b.unit(id).parts.iter().cloned();
    let groups: Vec<_> = groups
        .filter(|a| b.ability(a).name == "AbilitySelectableGroup")
        .collect();
    let (mut charged, mut waits) = (false, 0);
    while b.fixed_frame_cnt() < 900 {
        b.on_tick(|_, _| {});
        let casts = |a| b.ability(a).cast.active;
        charged = casts(&store) || charged && groups.iter().any(casts);
        for a in &groups {
            let mut children = b.ability(a).children.iter();
            if children.any(|(own, _)| casts(own)) {
                assert!(casts(a));
                waits += u32::from(charged && !casts(&store));
            }
        }
    }
    assert!(waits > 0);
}
