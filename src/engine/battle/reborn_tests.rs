use super::skill_component_tests::charged;
use super::*;
use crate::engine::{Flag, InstanceId};
use crate::entity::{Character, RebornData, TalentClass};
use std::sync::Arc;

#[derive(Debug)]
struct Grant(bool);
impl TalentClass for Grant {
    fn attached(&self, b: &BattleController, id: InstanceId, i: usize) -> bool {
        b.unit(id).talents[i].owner
    }
    fn grant(
        &self,
        b: &BattleController,
        id: InstanceId,
        i: usize,
        manual: bool,
    ) -> Option<RebornData> {
        (manual == self.0 && b.unit(id).talents[i].uses < 1).then(|| RebornData {
            duration: Fp::from(1),
            ratio: Fp::from_float(0.5),
            recharge: Fp::from(1),
            ..Default::default()
        })
    }
}
pub(super) fn grant(b: &mut BattleController, id: InstanceId, manual: bool) {
    let mut spec =
        super::ability_component_tests::talent(crate::entity::ComponentKey(0), None, false);
    spec.class = Arc::new(Grant(manual));
    spec.ability = None;
    let i = b.unit(id).talents.len();
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    b.mount_talent(id, i, true);
}
/// The state waits for a strictly later main wave; the tween remains on the battle clock (2B9C7D0).
#[test]
fn a_rebirth_waits_past_its_requested_wave() {
    let (mut b, id) = charged();
    let mut spec =
        super::ability_component_tests::talent(crate::entity::ComponentKey(0), None, false);
    let (data, prefabs) = &*super::side_tests::DATA;
    crate::stage::prefab::shipped::pope_reborn(data, prefabs, &mut spec);
    assert_eq!(spec.raw.int("after_wave_cnt"), Some(1));
    let i = b.unit(id).talents.len();
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    b.mount_talent(id, i, true);
    b.suicide(id, false, false);
    let u = &b.unit(id).rebirth;
    assert_eq!(u.current.as_ref().unwrap().after_waves, Some(1));
    let before = u.remaining;
    let wave = u.entered_wave;
    b.scheduler_mut(scheduler::MAIN).completed_waves = wave + 1;
    b.tick_reborn(id, Fp::from_raw(1));
    assert_eq!(b.unit(id).rebirth.remaining, before);
    b.scheduler_mut(scheduler::MAIN).completed_waves += 1;
    b.tick_reborn(id, Fp::from_raw(1));
    assert_eq!(b.unit(id).rebirth.remaining, before - Fp::from_raw(1));
}

fn with_refused_mode() -> (BattleController, InstanceId) {
    use crate::read::{Log, Rule};
    let (mut b, id) = charged();
    let error = Log::load::<()>(|log| {
        Err(log.refuse("test".as_ref(), "_modes[1]", Rule::Data("bad animator")))
    })
    .unwrap_err();
    Arc::make_mut(&mut b.unit_mut(id).combat).modes[1].refusal =
        Some(crate::entity::Refusal(Arc::new(error)));
    assert!(b.switch_mode(id, 1).is_err());
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
    (b, id)
}

fn assert_refusal(b: &BattleController, id: InstanceId) {
    let BattleError::Mode(error) = b.game().unwrap().checked_result().unwrap_err() else {
        panic!("expected a refused mode");
    };
    assert_eq!(error.uid, b.instance_uid(id));
    assert_eq!((error.frame, error.mode), (b.fixed_frame_cnt(), 1));
    assert!(error.reason().to_string().contains("bad animator"));
    assert_eq!(b.unit(id).mode_index(), 0);
}

#[test]
fn a_refused_mode_cannot_be_entered_by_a_toggle() {
    use crate::stage::prefab::registered_tests::skill_part;
    let (mut b, id) = with_refused_mode();
    b.skill_mut(id).class = skill_part("skchr_svrash_2", &[]).class;
    assert!(b.cast_skill(id, false));
    assert_refusal(&b, id);
}

#[test]
fn a_refused_mode_cannot_be_entered_by_rebirth() {
    let (mut b, id) = with_refused_mode();
    grant(&mut b, id, false);
    b.suicide(id, false, false);
    b.unit_mut(id).rebirth.current.as_mut().unwrap().mode = 1;
    b.tick_reborn(id, Fp::from(2));
    assert_refusal(&b, id);
}

#[test]
fn zero_is_not_a_departure_and_completion_is_strict() {
    let (mut b, id) = charged();
    grant(&mut b, id, false);
    grant(&mut b, id, true);
    assert_eq!(b.unit(id).rebirth.count, 0);
    b.suicide(id, false, false);
    assert_eq!(b.character(id).state(), Character::REBORN);
    assert!(b.unit(id).has(Flag::Invincible));
    assert_eq!(b.unit(id).rebirth.count, 1);
    assert!(b.try_reborn(id, true));
    assert!(!b.try_reborn(id, true));
    assert_eq!(b.unit(id).rebirth.count, 2);
    b.tick_reborn(id, Fp::from(1));
    assert!(b.is_reborning(id));
    b.tick_reborn(id, Fp::from_raw(1));
    assert!(!b.is_reborning(id));
    assert_eq!(b.unit(id).hp, b.unit(id).max_hp() * Fp::from_float(0.5));
    assert!(!b.unit(id).has(Flag::Invincible));
    b.suicide(id, false, false);
    assert!(!b.unfinished(id));
}
#[test]
fn enemy_rebirth_resets_samples_before_release_and_only_the_final_death_counts() {
    use super::{
        ability_tests::load,
        side_tests::{advance_until, start},
    };
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().any(|(id, _)| b.alive(id)));
    let id = b.enemies().next().unwrap().0;
    let uid = b.instance_uid(id);
    let dt = Fp::from_float(0.1);
    b.set_position(id, (12., 12.));
    for _ in 0..5 {
        b.enemy_mut(id).sample_travel(dt);
    }
    let before = b.enemy(id).travel;
    assert!(before.distance > 4. && before.invalid > 0 && before.sampled > Fp::from(0));
    use super::{
        buff_tests::buff,
        node_tests::{act, with},
    };
    use crate::engine::BuffEvent;
    use serde_json::json;
    let measure = |b: &mut BattleController| {
        let node = act(
            "AssignEnemyMoveDistIntoBlackboard",
            json!({"_targetType":"BUFF_OWNER", "_blackboardKey":"distance"}),
        );
        let data = with(buff("travel", &[]), &[(BuffEvent::BuffStart, vec![node])]);
        let uid = b.put(id, Some(id), data);
        b.board(b.unit(id).buffs.board(uid)).number("distance")
    };
    assert_eq!(measure(&mut b), Some(before.distance));
    let no_rally: crate::engine::Listener =
        Arc::new(|_, _| panic!("ordinary rebirth is not a rally"));
    b.events
        .listen(BattleEvent::RallypointReborn, false, &no_rally);
    let counts = b.game().unwrap().counts();
    grant(&mut b, id, false);
    b.suicide(id, false, false);
    assert!(b.is_reborning(id));
    assert_eq!(b.instance_uid(id), uid);
    let now = b.enemy(id).travel;
    assert_eq!(
        (now.distance, now.sampled, now.invalid),
        (0., Fp::from(0), 0)
    );
    assert_eq!(b.game().unwrap().counts(), counts);
    b.tick_reborn(id, Fp::from(2));
    assert!(b.alive(id));
    assert_eq!(measure(&mut b), Some(0.));
    assert_eq!(b.instance_uid(id), uid);
    assert_eq!(b.game().unwrap().counts(), counts);
    b.suicide(id, false, false);
    let after = b.game().unwrap().counts();
    assert_eq!(after.finished_enemies_cnt, counts.finished_enemies_cnt + 1);
    assert_eq!(after.wave_enemies + 1, counts.wave_enemies);
}

#[test]
fn an_early_exit_cancels_the_tween_without_granting_completion_hp() {
    let (mut b, id) = charged();
    grant(&mut b, id, true);
    assert!(b.try_reborn(id, true));
    let hp = b.unit(id).hp;
    b.request_state(id, crate::entity::StateMachine::DEFAULT);
    assert!(b.is_reborning(id)); // Ordinary transitions cannot leave REBORN (2B72A24).
    b.stop_state(id);
    assert!(b.unit(id).rebirth.tween.is_none());
    assert!(!b.unit(id).has(Flag::Invincible));
    assert_eq!(b.unit(id).hp, hp);
}

#[test]
fn skip_reborn_is_not_force_or_no_source() {
    for no_source in [false, true] {
        let (mut b, id) = charged();
        grant(&mut b, id, false);
        b.suicide(id, no_source, true);
        assert_eq!(b.unit(id).rebirth.count, 0);
        assert!(!b.unfinished(id));
    }
}
