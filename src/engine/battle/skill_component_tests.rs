use super::ability_tests::SPOT;
use super::skill_tests::{alone, alone_on, fill, only, run_to};
use super::*;
use crate::engine::{BlackboardValue as Value, InstanceId};
use crate::entity::{Character, Registrant, Replaced};
use crate::stage::prefab::registered_tests::{skill_behaviour, skill_part};
use std::sync::Arc;

pub(super) fn charged() -> (BattleController, InstanceId) {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    fill(&mut b, id);
    (b, id)
}

use super::ability_component_tests::{grant, install, spec};
use super::buff_tests::flagged;
use super::talent_tests::keyed;
use crate::engine::{Flag, ability::Channel};
use crate::entity::{BehaviourData, ComponentKey, FinishReason, SkillEvent};
use crate::parts::ability::action::EmptyAbility;

fn behaviour(
    b: &mut BattleController,
    id: InstanceId,
    key: &str,
    changes: &[(&str, Json)],
    buffs: &[&str],
) -> usize {
    let (class, count) = skill_behaviour(key, changes);
    assert_eq!(count, buffs.len(), "{key}");
    let i = b.skill(id).behaviours.len();
    b.skill_mut(id).behaviours.push((
        class,
        BehaviourData {
            buffs: buffs.iter().map(|key| grant(key, 60)).collect(),
            ..Default::default()
        },
    ));
    i
}

#[test]
fn a_skill_numbers_the_signals_of_its_extra_abilities_only_if_it_says_so() {
    let signals = |key, numbered| {
        let part = skill_part(key, &[("_attachSignalIds", json!(numbered))]);
        let own = part.extra.into_iter().chain(part.retrigger);
        own.map(|(_, signal)| signal).collect::<Vec<_>>()
    };
    assert_eq!(signals("skchr_cello_3", 0), [None, None, None]);
    let numbered = [".extra.0", ".extra.1", ".extra.2"].map(|own| Some(own.to_owned()));
    assert_eq!(signals("skchr_cello_3", 1), numbered);
    assert_eq!(signals("skchr_hadiya_1", 0), [Some(".retrigger.1".into())]);
}

#[test]
fn dummy_attachment_is_opt_in() {
    for dummy in [false, true] {
        let (mut b, id) = charged();
        let a = b.main_skill(id);
        b.detach_ability(&a);
        b.unit_mut(id).dummy = true;
        let class = skill_part(
            "sktok_xb2obdg",
            &[("_attachInDummy", json!(u8::from(dummy)))],
        )
        .class;
        class.init(&mut b, id);
        assert_eq!(b.ability(&a).attached, dummy);
    }
}

#[test]
fn automatic_attach_waits_until_the_tick_after_expiry() {
    let (mut b, id) = charged();
    b.detach_ability(&b.main_skill(id));
    let class = skill_part("skchr_frncat_2", &[("_isInfinity", json!(0))]).class;
    let s = b.skill_mut(id);
    s.kind = crate::stage::SkillType::Auto;
    s.class = class.clone();
    s.state.free = true;
    Arc::make_mut(&mut s.fields).switch = false;
    Arc::make_mut(&mut s.board).put("duration", Value::Number(1.));
    for (count, on) in [(1, true), (1, false), (2, true)] {
        class.tick(&mut b, id, Fp::from(1));
        assert_eq!(
            (b.skill(id).state.count, b.skill_affecting(id)),
            (count, on)
        );
    }
}

#[test]
fn end_toggle_locks_local_click_until_entry_or_interrupt() {
    use crate::parts::{SKILLS, find};
    for (name, advanced) in [
        ("ToggleSkillWithEndAnimation", false),
        ("NothinAdvancedToggleSkill", true),
    ] {
        let (mut b, id) = charged();
        let data = json!({"_endAnim":"Idle","_switchToMode":0,"_switchToModeDown":false,"_downMode":0,"_restartFSM":false,"_useAbilityHandleToggle":true});
        let class = super::search_tests::part(&data, find(SKILLS, name).unwrap());
        b.skill_mut(id).class = class.clone();
        b.skill_mut(id).state.toggled = true;
        assert_eq!(class.begin_key(&b, id).as_deref(), Some("Idle"));
        assert_eq!(class.can_cast_check(&b, id), !advanced);
        assert!(b.op_trig_skill(id, false, false));
        assert!(b.skill(id).state.beginning);
        let mut fork = b.clone();
        assert!(!b.op_trig_skill(id, false, false));
        fork.interrupt_skill(id);
        assert!(!fork.skill(id).state.beginning);
        assert!(b.skill(id).state.beginning);
        super::side_tests::advance_until(&mut b, |b| !b.skill(id).state.beginning);
        assert!(!b.skill(id).state.toggled);
    }
}

#[test]
fn toggle_attachment_alone_does_not_stop_recovery() {
    let (mut b, id) = charged();
    let class = skill_part("sktok_spawnp", &[("_useAbilityHandleToggle", json!(1))]).class;
    b.skill_mut(id).class = class;
    assert!(b.cast_skill(id, false));
    assert!(b.skill(id).state.toggled && b.ability(&b.main_skill(id)).attached);
    assert!(!b.skill_affecting(id));
    run_to(&mut b, 75);
    assert!(b.unit(id).sp.value() > Fp::from(0));
}

#[test]
fn dying_blocks_use_and_silence_only_interrupts_an_effect() {
    let (mut b, id) = charged();
    b.unit_mut(id).machine.enter(Character::DYING);
    assert!(!b.skill_owner_ready(id));
    b.unit_mut(id)
        .machine
        .enter(crate::entity::StateMachine::DEFAULT);
    assert!(b.skill_owner_ready(id));
    Arc::make_mut(&mut b.skill_mut(id).fields).silenced = true;
    b.add_buff(id, Some(id), flagged("mute", Flag::Silenced))
        .unwrap();
    let timer = b.start_battle_coroutine(None, crate::engine::wait_for_fixed_seconds(2.));
    b.skill_mut(id).state.wait = Some(timer);
    b.tick_skill(id, Fp::from_raw(1));
    assert_eq!(b.skill(id).state.wait, Some(timer));
    b.ability_mut(&b.main_skill(id)).cast.active = true;
    b.tick_skill(id, Fp::from_raw(1));
    assert!(b.skill(id).state.wait.is_none());
}

#[test]
fn interrupted_callback_observes_escape_before_the_state_exits() {
    let (mut b, id) = charged();
    b.unit_mut(id).machine.enter(Character::SKILL);
    let a = b.main_skill(id);
    b.skill_mut(id).state.escape = Some(Fp::from(2));
    let finish = b.skill_once(id, true).unwrap();
    b.skill_mut(id).state.escape = None;
    finish(&mut b, &a, FinishReason::Interrupted, false);
    assert_eq!(b.skill(id).state.escape, Some(Fp::from(2)));
    b.skill_mut(id).state.escape = None;
    b.skill_once(id, true).unwrap()(&mut b, &a, FinishReason::Interrupted, false);
    assert_eq!(
        b.character(id).state(),
        crate::entity::StateMachine::DEFAULT
    );
}

#[test]
fn retrigger_charges_before_a_target_miss_and_refreshes_for_the_next_cast() {
    let (mut b, id) = charged();
    let class = skill_part("skchr_hadiya_1", &[]).class;
    let mut extra = super::ability_component_tests::animated();
    extra.empty = true;
    let a = install(&mut b, id, spec(extra));
    assert!(b.ready(&a));
    let index = ComponentKey(b.unit(id).parts.len());
    b.unit_mut(id).parts.push(a.clone());
    let s = b.skill_mut(id);
    s.class = class.clone();
    s.retrigger = Some(index);
    let board = Arc::make_mut(&mut s.board);
    board.put("retrigger_cost", Value::Number(2.));
    board.put("max_retrigger_cnt", Value::Number(-1.));
    board.put("retrigger_interval", Value::Number(0.5));
    class.init(&mut b, id);
    let mut outside = b.clone();
    let available = outside.game().unwrap().cost();
    let s = outside.skill_mut(id);
    Arc::make_mut(&mut s.board).put("max_retrigger_cnt", Value::Number(2.));
    s.state.required_cost = Some(available);
    assert!(outside.skill_available(id));
    assert!(!class.retrigger(&mut outside, id));
    outside.skill_mut(id).state.required_cost = Some(available - 2);
    assert!(class.retrigger(&mut outside, id));
    let from = b.trace().unwrap().len();
    assert!(b.cast_skill(id, false));
    // The main cast costs nothing, and the source still hears of it.
    let paid = b.trace().unwrap()[from..].iter();
    let paid = paid.filter(|r| matches!(r.event, crate::trace::Event::CostMod { delta: 0, .. }));
    assert_eq!(paid.count(), 1);
    assert!(!class.retrigger(&mut b, id));
    Arc::make_mut(&mut b.skill_mut(id).board).put("max_retrigger_cnt", Value::Number(2.));
    let before = b.game().unwrap().cost();
    let trigger = b.unit(id).combat.modes[0].trigger.unwrap();
    b.skill_mut(id).trigger = Some(trigger);
    Arc::make_mut(&mut b.skill_mut(id).fields).no_target = false;
    assert!(!class.retrigger(&mut b, id));
    assert_eq!(b.game().unwrap().cost(), before - 2);
    assert_eq!(b.skill(id).state.retrigger_left, Fp::from_float(0.5));
    assert!(!class.retrigger(&mut b, id));
    class.tick(&mut b, id, Fp::from(1));
    Arc::make_mut(&mut b.skill_mut(id).fields).no_target = true;
    assert!(class.retrigger(&mut b, id));
    assert_eq!(b.skill(id).state.retriggers, 2);
    assert!(!class.retrigger(&mut b, id));
    b.skill_end(id);
    assert_eq!(
        (
            b.skill(id).state.retriggers,
            b.skill(id).state.retrigger_left
        ),
        (0, Fp::from(0))
    );
    assert!(b.ability(&a).attached);
    b.finish_skill(id);
    assert!(!b.ability(&a).attached);
}

// 2A572A0, 2A59260: skchr_texas2_1 ends once more before its owner casts it again after a kill.
#[test]
fn every_end_of_a_skill_is_told_unless_the_attack_told_it_ahead() {
    use crate::engine::event_pool::{Arg, Listener, UnitEvent};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    let (mut b, id) = charged();
    let count = Arc::new(AtomicU32::new(0));
    let heard = count.clone();
    let hear: Listener = Arc::new(move |_, _| {
        heard.fetch_add(1, Relaxed);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::SkillEnd, false, &hear);
    let mut told = |run: &dyn Fn(&mut BattleController)| {
        run(&mut b);
        count.swap(0, Relaxed)
    };
    told(&|b| b.skill_start(id));
    assert_eq!(told(&|b| b.skill_end(id)), 1);
    assert_eq!(told(&|b| b.skill_end(id)), 1);

    let attacked = |b: &mut BattleController| b.emit(UnitEvent::AttackFinished, id, Arg::Nothing);
    told(&|b| {
        Arc::make_mut(&mut b.skill_mut(id).fields).early_end = true;
        b.skill_start(id);
    });
    assert_eq!(told(&attacked), 1);
    assert_eq!(told(&attacked), 0);
    assert_eq!(told(&|b| b.skill_end(id)), 0);
    told(&|b| b.skill_start(id));
    assert_eq!(told(&|b| b.skill_end(id)), 1);
}

#[test]
fn during_replaces_its_grants_but_after_leaves_them_to_expire() {
    let (mut b, id) = charged();
    behaviour(&mut b, id, "skchr_ceylon_1", &[], &["during"]);
    behaviour(&mut b, id, "sktok_bqmleea", &[], &["after", "after2"]);
    b.skill_event(id, SkillEvent::End);
    assert!(keyed(&b, id, "after").is_empty());
    b.skill_event(id, SkillEvent::Start);
    let first = keyed(&b, id, "during");
    b.skill_event(id, SkillEvent::Start);
    assert_eq!(keyed(&b, id, "during").len(), 1);
    assert_ne!(keyed(&b, id, "during"), first);
    b.skill_event(id, SkillEvent::End);
    assert!(keyed(&b, id, "during").is_empty());
    let granted = keyed(&b, id, "after");
    assert_eq!(granted.len(), 1);
    b.skill_event(id, SkillEvent::End);
    b.skill_event(id, SkillEvent::Start);
    assert_eq!(keyed(&b, id, "after"), granted);
}

#[test]
fn chant_buffs_follow_two_independent_timers_and_interrupt_cleanup() {
    let (mut b, id) = charged();
    let i = behaviour(
        &mut b,
        id,
        "skchr_marcil_3",
        &[
            ("_finishBuffWhenSkillEnd", json!(1)),
            ("_suspendableWhenExtraChant", json!(1)),
        ],
        &["start", "main", "extra"],
    );
    let data = Arc::make_mut(&mut b.skill_mut(id).board);
    data.put("chant_duration", Value::Number(1.));
    data.put("extra_chant_duration", Value::Number(2.));
    b.skill_event(id, SkillEvent::ChantStart);
    let mut cut = b.clone();
    cut.stop_skill(id);
    assert!(!cut.skill(id).state.chanting() && keyed(&cut, id, "start").is_empty());
    assert_eq!(keyed(&b, id, "start").len(), 1);
    let rest = Fp::from_raw(40);
    b.skill_event(id, SkillEvent::Tick(Fp::from(1) - rest));
    assert!(keyed(&b, id, "main").is_empty());
    b.skill_event(id, SkillEvent::Tick(rest));
    assert_eq!(keyed(&b, id, "main").len(), 1);
    assert_eq!(b.skill(id).state.chant[1].unwrap().remaining, Fp::from(2));
    assert!(b.skill(id).behaviours[i].0.chant().unwrap().suspend[1]);
    b.skill_event(id, SkillEvent::Tick(Fp::from(1)));
    assert!(keyed(&b, id, "extra").is_empty());
    b.skill_event(id, SkillEvent::Tick(Fp::from(1)));
    b.skill_event(id, SkillEvent::ChantFinish);
    assert_eq!(keyed(&b, id, "extra").len(), 1);
    assert_eq!(b.skill(id).behaviours[i].1.given.len(), 3);
    b.skill_event(id, SkillEvent::End);
    assert!(keyed(&b, id, "extra").is_empty());
}

#[test]
fn progress_hook_locks_unlocks_restores_and_resets_shared_pairs() {
    use crate::entity::ProgressAction::*;
    use crate::parts::tile::TileClass;
    use crate::stage::GridPosition;

    type Calls = Vec<(InstanceId, bool)>;
    #[derive(Debug)]
    struct Reset;
    impl TileClass for Reset {
        fn exclude_from_reset(
            &self,
            b: &mut BattleController,
            g: GridPosition,
            id: InstanceId,
            add: bool,
        ) {
            b.cell_state(g).get_mut::<Calls>().push((id, add));
        }
    }

    let (mut b, id) = charged();
    behaviour(&mut b, id, "skchr_kalts2_3", &[], &["restore", "end"]);
    b.skill_mut(id).state.remaining = Fp::from(4);
    assert!(b.progress_action(id, Lock));
    let locked = b.skill_progress(id);
    b.skill_event(id, SkillEvent::Tick(Fp::from(1)));
    assert_eq!(b.skill_progress(id), locked);
    assert!(b.progress_action(id, Unlock));
    assert_eq!(
        b.skill(id).state.progress_timer.unwrap().remaining,
        locked * Fp::from(4)
    );
    assert!(!b.progress_action(id, Restore));
    for (k, v) in [
        ("kalts2_restore_skill_progress", 1.),
        ("kalts2_skill_progress", 0.5),
        ("kalts2_keep_tile_option", 1.),
    ] {
        b.shared_data(id).put(k, Value::Number(v));
    }
    Arc::make_mut(&mut b.skill_mut(id).board).put("duration", Value::Number(6.));
    assert!(b.progress_action(id, Restore));
    assert_eq!(
        b.shared_data(id).number("kalts2_keep_tile_option"),
        Some(0.)
    );
    assert_eq!(keyed(&b, id, "restore").len(), 1);
    b.skill_event(id, SkillEvent::Tick(Fp::from(3)));
    assert_eq!(keyed(&b, id, "end").len(), 1);
    assert!(b.skill(id).state.progress_timer.is_none());
    let root = b.root_tile(id).unwrap();
    b.tile_mut(root).behaviours = Arc::from([Arc::new(Reset) as Arc<dyn TileClass>]);
    b.cell_state(root).add(Calls::new());
    b.unit_mut(id).finish_reason = Some(Reason::MoveLikeRespawnSelf);
    for v in [1., 0.] {
        b.shared_data(id)
            .put("kalts2_respawn_in_place", Value::Number(v));
        b.skill_event(id, SkillEvent::Leave);
        assert_eq!(b.shared_data(id).number("kalts2_keep_tile_option"), Some(v));
    }
    assert_eq!(b.cell(root).get::<Calls>(), &[(id, true), (id, false)]);
}

#[test]
fn pre_registration_tests_availability_before_search_and_cancels_only_its_owner() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    let class = skill_part("skchr_threye_1", &[("_allowReplacementOnTick", json!(1))]).class;
    let mode = &b.unit(id).combat.modes[0];
    let trigger = mode.trigger.unwrap();
    b.skill_mut(id).trigger = Some(trigger);
    let t = b.skill_trigger(id).unwrap();
    b.trigger_mut(&t).ticker.next = b.fixed_frame_cnt();
    let original = b.trigger(&t).ticker.next;
    b.unit_mut(id).sp.set(Fp::from(0));
    b.skill_mut(id).class = class.clone();
    class.tick(&mut b, id, Fp::from(1));
    assert_eq!(b.trigger(&t).ticker.next, original);
    let attack = b.raw_channel(id, Channel::Attack).unwrap();
    b.register_replacement(
        id,
        Replaced {
            by: Registrant::Skill,
            ability: b.main_skill(id),
            trigger: None,
            cancel_on_miss: false,
        },
    );
    b.skill_mut(id).state.pre_registered = true;
    assert!(class.before(&mut b, id, Channel::Attack, &attack));
    assert!(!b.has_replacement(id, Registrant::Skill));
    b.skill_mut(id).class = skill_part("skchr_ccheal_1", &[]).class;
    b.skill(id).class.clone().tick(&mut b, id, Fp::from(1));
    assert_ne!(b.trigger(&t).ticker.next, original);
}

#[test]
fn a_stun_protects_only_an_affecting_suspendable_skill() {
    let (mut b, id) = charged();
    let class = skill_part(
        "skchr_quercu_1",
        &[("_keepSkillStateWhenStunned", json!(1))],
    )
    .class;
    b.skill_mut(id).class = class.clone();
    let mut before = b.clone();
    before
        .add_buff(id, Some(id), super::buff_tests::stunning())
        .unwrap();
    assert!(!class.protected(&before, id));
    assert!(b.cast_skill(id, false));
    assert!(!class.protected(&b, id));
    b.add_buff(id, Some(id), super::buff_tests::stunning())
        .unwrap();
    assert!(class.protected(&b, id));
}

#[test]
fn a_passive_can_trigger_only_the_manual_skill_it_was_given() {
    use crate::stage::SkillType;
    use crate::stage::prefab::{AssetKind, shipped::Shipped};
    let (mut b, id) = charged();
    let part = Shipped::open()
        .ability(
            AssetKind::Token,
            "trap_184_vtarsn",
            "AutoTriggerSkillAbility",
        )
        .unwrap()
        .specs
        .pop()
        .unwrap();
    Arc::make_mut(&mut b.skill_mut(id).fields).switch = false;
    b.skill_mut(id).kind = SkillType::Auto;
    let ignored = install(&mut b, id, part.clone());
    b.skill_mut(id).kind = SkillType::Manual;
    let auto = install(&mut b, id, part);
    let dt = b.delta_play_time_fp();
    b.tick_ability(&ignored, dt);
    assert!(b.skill_available(id));
    b.skill_mut(id).state.manual_only = true;
    b.tick_ability(&auto, dt);
    assert!(b.skill_available(id));
    b.skill_mut(id).state.manual_only = false;
    b.tick_ability(&auto, dt);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
}

#[test]
fn checked_remote_skill_must_pass_the_trigger_before_entering() {
    let (mut b, id) = charged();
    let t = super::search_tests::triggers(&mut b, id, |s| {
        super::search_tests::trigger(s, "NeverTrigger", json!({}), None, vec![])
    });
    let i = b.unit(id).triggers.iter().position(|v| *v == t).unwrap();
    b.skill_mut(id).trigger = Some(crate::entity::TriggerId(i));
    let node = super::node_tests::shipped_act("tocka_s2[auto_skill]", "TriggerSkill")
        .but("_targetType", json!("BUFF_OWNER"));
    assert!(b.skill_available(id));
    assert!(!run(&mut b, id, 0, std::slice::from_ref(&node)));
    assert_ne!(b.character(id).state(), Character::SKILL);
    assert!(run(
        &mut b,
        id,
        0,
        &[node.but("_checkBeforeTrigger", json!(false))]
    ));
}
#[test]
fn remote_reason_is_checked_after_availability_and_not_visibility() {
    let (mut b, id) = charged();
    b.skill_mut(id).config.cost = 10;
    b.unit_mut(id).sp.set(Fp::from(10));
    let fields = Arc::make_mut(&mut b.skill_mut(id).fields);
    fields.switch = false;
    fields.hidden = true;
    b.skill_mut(id).state.manual_only = true;
    assert!(!b.op_trig_skill(id, true, false));
    let act = super::node_tests::shipped_act("trigger_token_skill", "TriggerTokenSkill");
    assert!(run(&mut b, id, 0, &[act]));
    assert_eq!(b.unit(id).sp.value(), Fp::from(10));
    let mut fork = b.clone();
    b.skill_mut(id).state.manual_only = false;
    assert!(b.op_trig_skill(id, true, false));
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    fork.character_mut(id).skill = None;
    assert!(!fork.op_trig_skill(id, true, false));
    assert_eq!(fork.unit(id).sp.value(), Fp::from(10));
}

#[test]
fn burst_discard_uses_one_child_and_unlocks_after_the_main_callback() {
    use super::ability_component_tests::{animated, assignment};
    use super::search_tests::{part, trigger, triggers};
    use crate::parts::ability::group::{Group, Selectable, Selection};
    use crate::parts::behaviour::counter::EventCounter;
    use crate::parts::{SKILLS, find};
    let (mut b, id) = charged();
    let class = part(
        &json!({"_burstOnOverload":false,"_finishSkillWithProgress":true,"_canDiscardRemainingCount":true,"_fetchFromMainAttack":true,"_fromMainRawAttack":false,"_modeIndex":0,"_useExtraModeProgress":false}),
        find(SKILLS, "BurstCastSkill").unwrap(),
    );
    let slot = || Selection {
        input: false,
        trigger_direct: false,
    };
    let mut group = spec(Group {
        plan: Arc::new(Selectable {
            slots: vec![slot()],
            burst: Some((slot(), vec![grant("burst", 1)].into())),
            index: 0,
            sequential: false,
            first_changed: false,
            follow: false,
            reset: false,
            reset_cd: false,
            extend: true,
            check_always: false,
            sub_precast: false,
            current_only: true,
            escape_index: None,
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: true,
        escape: false,
    });
    group.children = vec![(ComponentKey(0), None), (ComponentKey(1), None)];
    group.behaviours.push(Arc::new(EventCounter {
        event: crate::entity::AbilityEvent::SpellOn,
        alternate: false,
        maximum: 5,
        cost: 1,
        repeat: false,
        after_end: true,
        immediate: false,
        attack_finish: false,
        wait_period: false,
        recover_limit: None,
    }));
    let t = triggers(&mut b, id, |s| {
        trigger(s, "AlwaysTrigger", json!({}), None, vec![])
    });
    let parts = b.make_abilities(id, &[spec(animated()), spec(animated()), group]);
    let a = &parts[2];
    b.give_ability(a, id, &assignment());
    b.attach_ability(a, id, false);
    b.unit_mut(id).modes[0].attack = Some(a.clone());
    b.unit_mut(id).modes[0].trigger = Some(t);
    b.skill_mut(id).class = class.clone();
    class.init(&mut b, id);
    assert!(b.cast_skill(id, false));
    assert!(class.use_skill(&mut b, id));
    assert!(b.ability(&parts[1]).cast.active && !b.ability(&parts[0]).cast.active);
    assert_eq!(keyed(&b, id, "burst").len(), 1);
    assert_eq!(class.progress(&b, id), Some(Fp::from(1)));
    let mut fork = b.clone();
    assert!(!class.before(&mut b, id, Channel::Attack, a));
    assert!(!class.discardable(&b, id));
    let main = b.main_skill(id);
    let finish = b.ability(&main).on_finish.clone().unwrap();
    finish(&mut b, &main, FinishReason::Interrupted, false);
    assert!(b.skill(id).state.waiting_end);
    assert!(class.before(&mut b, id, Channel::Attack, a));
    assert!(!class.before(&mut fork, id, Channel::Attack, a));
}

#[test]
fn projectile_chant_waits_for_arrival_and_interrupt_cancels_the_grant() {
    use super::search_tests::{Finder, part};
    use crate::entity::{Animation, Timeline};
    use crate::parts::{SKILL_BEHAVIOURS, find, skill::BehaviourReader};
    let mut b = alone(SPOT, &[], |r| {
        use super::projectile_tests::{made, simple};
        r.shots
            .insert("chant".into(), Arc::new(made("chant", simple(30.), vec![])));
    });
    run_to(&mut b, 40);
    let id = only(&b);
    fill(&mut b, id);
    let BehaviourReader::Stages(read, _) =
        find(SKILL_BEHAVIOURS, "ChantWithProjectileBeforeSkill").unwrap()
    else {
        unreachable!()
    };
    let class = part(
        &json!({"_animation":{"beginAnim":"takeoff","loopAnim":"wait","endAnim":"land"},"_suspendableWhenMainChant":false,"_suspendableWhenExtraChant":false,"_finishBuffWhenSkillEnd":true,"_projectileKey":"chant","_mountPointType":2,"_finishWhenProjectileInvalid":true,"_afterEndAnim":"after","_interruptProjectileOnEndAnim":true}),
        |f| read(f, [0, 0, 0]),
    );
    let s = Finder::circle(2., json!({})).give(&mut b, id);
    let tiles = Some(crate::entity::SelectorId(
        b.unit(id).selectors.iter().position(|v| *v == s).unwrap(),
    ));
    b.skill_mut(id).behaviours.push((
        class,
        BehaviourData {
            tiles,
            buffs: vec![grant("after", 5)],
            ..Default::default()
        },
    ));
    Arc::make_mut(&mut b.skill_mut(id).board).put("chant_duration", Value::Number(0.1));
    for key in ["takeoff", "wait", "land", "after"] {
        let t = Some(Arc::new(Timeline {
            name: key.into(),
            duration: if key == "after" { 0.2 } else { 1. / 30. },
            markers: Arc::default(),
        }));
        Arc::make_mut(&mut b.unit_mut(id).clips).0.insert(
            key.into(),
            Arc::new(Animation {
                faces: [t.clone(), t, None],
                mounts: Default::default(),
                speed: 1.,
                looping: false,
            }),
        );
    }
    b.face_to(id, (-1., 0.), true, false);
    assert!(b.op_trig_skill(id, false, false));
    assert!(b.skill(id).state.chanting());
    assert_eq!(
        b.unit(id).face_to,
        crate::math::DIRECTIONS[b.unit(id).direction as usize]
    );
    run_to(&mut b, 42);
    let p = b
        .shots()
        .into_iter()
        .next()
        .expect("launched after takeoff");
    let mut interrupted = b.clone();
    interrupted.stop_skill(id);
    let mut missing = b.clone();
    missing.stop_shot(p.lock(&missing).unwrap());
    run_to(&mut b, 45);
    assert!(b.skill(id).state.chanting());
    b.shot_mut(p.lock(&b).unwrap()).reached = true;
    run_to(&mut b, 48);
    assert_eq!(keyed(&b, id, "after").len(), 1);
    for other in [&mut interrupted, &mut missing] {
        run_to(other, 48);
        assert!(keyed(other, id, "after").is_empty());
    }
    run_to(&mut b, 58);
    assert!(!b.skill(id).state.chanting() && keyed(&b, id, "after").is_empty());
}

#[test]
fn ammunition_is_latched_capped_discarded_and_reset_by_the_tick() {
    use crate::entity::AbilityEvent;
    use crate::parts::behaviour::counter::{Count, EventCounter};
    let (mut b, id) = charged();
    let class = skill_part(
        "skchr_lemuen_3",
        &[
            ("_modeIndex", json!(0)),
            ("_useExtraModeProgress", json!(1)),
            ("_checkBulletProgressValid", json!(1)),
        ],
    )
    .class;
    let mut make = |maximum| {
        let mut data = spec(EmptyAbility(false));
        data.behaviours.push(Arc::new(EventCounter {
            event: AbilityEvent::SpellOn,
            alternate: false,
            maximum,
            cost: 1,
            repeat: false,
            after_end: true,
            immediate: false,
            attack_finish: false,
            wait_period: false,
            recover_limit: Some(2),
        }));
        install(&mut b, id, data)
    };
    let (a, other) = (make(5), make(9));
    b.unit_mut(id).modes[0].attack = Some(a.clone());
    let mut second = b.unit(id).modes[0].clone();
    second.attack = Some(other.clone());
    b.unit_mut(id).modes.truncate(1);
    b.unit_mut(id).modes.push(second);
    b.skill_mut(id).class = class.clone();
    Arc::make_mut(&mut b.skill_mut(id).fields).counter_modes = vec![1];
    class.init(&mut b, id);
    assert!(b.cast_skill(id, false));
    b.behaviour_mut::<Count>(&a, 0).used = 1;
    b.behaviour_mut::<Count>(&other, 0).used = 2;
    b.unit_mut(id).mode = 1;
    assert_eq!(class.progress(&b, id), Some(Fp::from(2) / Fp::from(5)));
    let mut recovered = b.clone();
    let restore = act(
        "AmmoSkillCountModifier",
        json!({
            "_targetType":"BUFF_OWNER", "_modifyMaxCount":false,"_restoreMaxCount":false,
            "_addCountBBKey":null,"_addCount":0,"_addCountUsePercent":false,
            "_recoverEventCount":true,"_recoverCountBBKey":"charge","_recoverCount":0,
            "_recoverCountUsePercent":true,"_recoverSkipLimitCheck":false,
            "_consumeEventCount":false,"_consumeCount":0,"_consumeCountBBKey":null,
            "_discardRemainingCount":false,"_discardSoft":false,"_triggerConsumeEvent":false,
            "_useEvtRetAsReturnValue":true
        }),
    )
    .with("charge", 0.21);
    assert!(run(&mut recovered, id, 0, std::slice::from_ref(&restore)));
    assert_eq!(recovered.behaviour::<Count>(&other, 0).used, 0);
    assert_eq!(recovered.behaviour::<Count>(&a, 0).used, 1);
    recovered.behaviour_mut::<Count>(&other, 0).used = 1;
    assert!(!run(&mut recovered, id, 0, &[restore]));
    let mut natural = b.clone();
    natural.behaviour_mut::<Count>(&other, 0).used = 9;
    natural.behaviour_mut::<Count>(&other, 0).ready_to_reset = true;
    assert_eq!(class.progress(&natural, id), Some(Fp::from(0)));
    assert!(class.discardable(&natural, id));
    class.tick(&mut natural, id, Fp::from_raw(1));
    assert_eq!(natural.behaviour::<Count>(&a, 0).used, 0);
    assert_eq!(natural.behaviour::<Count>(&other, 0).used, 0);
    assert!(class.use_skill(&mut b, id));
    assert!(b.skill_affecting(id));
    for key in [&a, &other] {
        let count = b.behaviour::<Count>(key, 0);
        assert_eq!(count.used, count.maximum);
        assert!(count.ignore_until_cast && count.ready_to_reset);
    }
    class.tick(&mut b, id, Fp::from_raw(1));
    assert!(!b.skill_affecting(id));
    assert_eq!(b.behaviour::<Count>(&a, 0).used, 0);
    b.unit_mut(id).mode = 0;
    class.tick(&mut b, id, Fp::from_raw(1));
    assert_eq!(class.progress(&b, id), Some(Fp::from(1)));
    fill(&mut b, id);
    class.use_skill(&mut b, id);
    assert_eq!(
        b.skill(id)
            .state
            .own
            .get::<crate::parts::skill::Ammunition>()
            .discards,
        0
    );
}

#[test]
fn range_switch_affects_new_dynamic_bindings_not_live_ones() {
    use super::ability_component_tests::assignment;
    let (mut b, id) = charged();
    let ranges = &mut b.skill_mut(id).ranges;
    ranges.index = -1;
    ranges.usage = 4;
    ranges.skill = Some("3-7".into());
    ranges.fallback[0] = Some("4-1".into());
    b.unit_mut(id).default_mode = 0;
    let register = |b: &mut BattleController| {
        b.register_dynamic(id, "new".into(), &assignment(), true, |b, _| {
            b.make_abilities(id, &[spec(EmptyAbility(false))]).pop()
        })
    };
    register(&mut b);
    let switch = act(
        "SwitchSkillRangeIdModeIndex",
        json!({"_targetType":"BUFF_OWNER","_mode":0}),
    );
    assert!(run(&mut b, id, 0, &[switch]));
    register(&mut b);
    let ids: Vec<_> = b
        .unit(id)
        .dynamics
        .iter()
        .map(|d| d.data.range.id.as_deref().unwrap())
        .collect();
    assert_eq!(ids, ["4-1", "3-7"]);
}

#[test]
fn assignment_reaches_the_skill_and_its_own_ability() {
    for (name, cost, kind, scale) in [
        (SPOT, 40, 1, None),
        ("char_381_bubble", 45, 1, None),
        ("char_201_moeshd", 30, 1, None),
        ("char_226_hmau", 6, 4, Some(("heal_scale", 1.))),
        ("char_210_stward", 5, 2, Some(("atk_scale", 1.5))),
    ] {
        let tile = if kind == 2 { (4, 3) } else { (2, 2) };
        let b = alone_on(name, tile, &[], |_| {});
        let id = only(&b);
        assert_eq!(
            (b.skill(id).config.cost, b.unit(id).sp.kinds),
            (cost, kind),
            "{name}"
        );
        let a = b.main_skill(id);
        assert_eq!(b.ability(&a).attached, scale.is_none(), "{name}");
        if let Some((key, value)) = scale {
            assert_eq!(
                b.board(Some(&b.ability(&a).board))
                    .number(key)
                    .unwrap_or(1.),
                value,
                "{name}"
            );
        }
    }
}

#[test]
fn minimum_precedes_free_and_global_counters_are_distinct() {
    let (mut b, id) = charged();
    b.skill_mut(id).state.free = true;
    b.skill_mut(id).state.minimum = 41;
    assert!(!b.enough(id));
    b.skill_mut(id).state.minimum = 40;
    b.skill_mut(id).state.maximum = 1;
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 70);
    assert_eq!((b.skill(id).state.count, b.skill_count(id)), (1, 1));
    assert!(b.used_up(id));
    assert_eq!(b.unit(id).sp.value(), Fp::from(40));
    b.skill_mut(id).state.count = 0;
    assert!(!b.used_up(id));
    Arc::make_mut(&mut b.skill_mut(id).fields).global = true;
    assert!(b.used_up(id));
}

#[test]
fn replacement_is_owned_by_the_registrant_not_the_ability() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    let a = b.main_skill(id);
    b.register_replacement(
        id,
        Replaced {
            by: Registrant::Talent(1),
            ability: a.clone(),
            trigger: None,
            cancel_on_miss: false,
        },
    );
    assert!(!b.cancel_replacement(id, Registrant::Skill));
    assert!(b.ability(&a).attached);
    assert!(b.cancel_replacement(id, Registrant::Talent(1)));
    assert!(!b.ability(&a).attached);
}

use super::node_tests::{act, run};
use serde_json::{Value as Json, json};

#[test]
fn automatic_request_and_recheck_after_begin_are_separate() {
    let (mut b, id) = charged();
    assert!(!b.use_auto_skill_to_target(id, None));
    assert!(b.skill(id).state.pending.is_none());
    let chant = skill_part("sktok_trpot_1", &[("_suspendableWhenMainChant", json!(1))])
        .behaviours
        .remove(0)
        .0;
    let mut data = crate::entity::BehaviourData::default();
    data.buffs
        .push(super::ability_component_tests::grant("chant-start", 1));
    let s = b.skill_mut(id);
    s.behaviours.push((chant, data));
    Arc::make_mut(&mut s.board).put("chant_duration", Value::Number(0.2));
    assert!(b.op_trig_skill(id, false, false));
    assert!(b.skill(id).state.chanting());
    let mut other = b.clone();
    b.unit_mut(id).sp.set(Fp::from(39));
    run_to(&mut b, 50);
    run_to(&mut other, 50);
    assert_eq!(
        (b.skill(id).state.count, other.skill(id).state.count),
        (0, 1)
    );
    assert_eq!(b.unit(id).sp.value(), Fp::from(39));
    assert_ne!(b.character(id).state(), Character::SKILL);
}

#[test]
fn force_progress_never_sends_overload_synchronously() {
    let (mut b, id) = charged();
    Arc::make_mut(&mut b.skill_mut(id).fields).overload = true;
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 65);
    assert!(b.force_overload(id));
    assert!(!b.skill(id).state.overloaded);
    b.tick_skill(id, Fp::from_raw(1));
    assert!(b.skill(id).state.overloaded);
    assert!(!b.force_overload(id));
}

#[test]
fn addition_pays_then_attaches_without_replacing_the_attack() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    run_to(&mut b, 40);
    fill(&mut b, id);
    let class = skill_part("skchr_ccheal_1", &[]).class;
    b.skill_mut(id).class = class;
    let old = b.channel(id, crate::engine::ability::Channel::Attack);
    assert!(b.cast_skill(id, false));
    assert_eq!(b.channel(id, crate::engine::ability::Channel::Attack), old);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    assert!(b.ability(&b.main_skill(id)).attached);
}

#[test]
fn multi_appear_can_be_armed_again_but_ordinary_cannot() {
    for (name, multiple) in [("sktok_bqmleea", false), ("skchr_phatom_2", true)] {
        let (mut b, id) = charged();
        let class = skill_part(name, &[("_castOnLocate", json!(1))]).class;
        b.skill_mut(id).class = class.clone();
        class.born(&mut b, id);
        assert!(!b.skill(id).state.appeared);
        class.locate(&mut b, id);
        assert!(b.skill(id).state.appeared);
        assert!(!b.skill_available(id));
        let arm = act(
            "SetMultiAppearSkillPendingToCast",
            json!({"_targetType":"BUFF_OWNER"}),
        );
        assert!(run(&mut b, id, 0, &[arm]));
        assert_eq!(b.skill_available(id), multiple);
    }
}

#[test]
fn suspend_gate_checks_the_current_cast_number() {
    let (mut b, id) = charged();
    let class = skill_part("skchr_quercu_1", &[("_suspendableLimitedTimes", json!(1))]).class;
    b.skill_mut(id).class = class.clone();
    assert!(b.op_trig_skill(id, false, false));
    run_to(&mut b, 65);
    assert!(class.discardable(&b, id));
    b.skill_mut(id).state.count = 2;
    assert!(!class.discardable(&b, id));
    b.skill_mut(id).state.count = 1;
    assert!(b.op_trig_skill(id, false, false));
    assert!(!b.skill_affecting(id));
}

#[test]
fn cost_cast_charges_both_resources_and_shared_bits_are_not_interchangeable() {
    let (mut b, id) = charged();
    let before = b.game().unwrap().cost();
    assert!(before >= 2);
    b.skill_mut(id).class = skill_part("skchr_catap2_1", &[]).class;
    Arc::make_mut(&mut b.skill_mut(id).board).put("cost", Value::Number(2.));
    b.skill(id).class.clone().init(&mut b, id);
    Arc::make_mut(&mut b.skill_mut(id).board).put("cost", Value::Number((before + 1) as f32));
    assert!(b.skill_available(id));
    assert!(b.cast_skill(id, false));
    assert_eq!(b.game().unwrap().cost(), before - 2);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    for (flags, expected) in [(0x40000, false), (2 | 64 | 0x20000, true)] {
        let mut snapshot = b.snapshot();
        snapshot.modifier.flags = flags;
        let check = act(
            "CheckIfDamageHasSharedFlags",
            json!({"_sharedFlags":"IS_RETRIGGER_SKILL_USING","_isUnset":false}),
        );
        assert_eq!(
            super::node_tests::run_as(&mut b, &[check], crate::engine::action::BUFF, &mut snapshot),
            expected
        );
    }
}
