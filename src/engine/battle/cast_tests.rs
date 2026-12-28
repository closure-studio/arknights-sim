//! What a cast does as it starts (AbilityStandard.CastDirectly 268DC1C, Ability.StartCastingInternal 268C370).
use super::BattleController;
use super::ability_tests::input;
use super::buff_tests::{buff, crowd, run_for, struck};
use super::event_tests::{costs, pays};
use super::lifecycle::Reason;
use super::node_tests::{cost, finish_buff, named, trigger, with};
use super::sequence_tests::{acts, gives, with_group};
use super::side_tests::{DATA, start};
use super::skill_tests::{fill, only, run_to};
use super::talent_tests::neighbours;
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::{BuffEvent, Fp, InstanceId};
use crate::entity::{AbilityBuff, ComponentKey, DamageType, StateMachine};
use crate::stage::Run;
use crate::trace::Event;
use std::sync::Arc;

/// What a [`Meets`] does with the ability that starts.
type Act = fn(&mut BattleController, InstanceId, ComponentKey);

/// A part of no class, for the ability of the context.
struct Meets(Act);

impl std::fmt::Debug for Meets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Meets")
    }
}

impl ActionNode for Meets {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let a = snapshot.ability.as_ref().unwrap();
        let owner = battle.ability_owner(a);
        let i = battle
            .unit(owner)
            .parts
            .iter()
            .position(|part| part == a)
            .unwrap();
        (self.0)(battle, owner, ComponentKey(i));
        true
    }
}

fn meets(event: BuffEvent, act: Act) -> AbilityBuff {
    let list = ActionList::new(vec![Box::new(Meets(act))]);
    let mut meets = pays("meets", &[]);
    meets.edit().template = named(Arc::new([(event, list)].into()));
    meets
}

/// Pays 1 for an ability that is casting, and 10 more once its cooldown runs.
fn tells(b: &mut BattleController, id: InstanceId, ability: ComponentKey) {
    let a = b.part(id, ability.0);
    let (casts, runs) = (a.cast.active, !a.cooldown.ready());
    b.modify_cost(None, 100 + i32::from(casts) + 10 * i32::from(runs));
}

/// 268DEDC-EE4, 268C3E0 and 2692AD0: the cooldown is reset, the ability is casting, and only then event 16
/// comes, whatever starts the cast. A group resets its own cooldown last (3069048-74).
#[test]
fn an_ability_is_casting_when_its_start_is_heard_of() {
    let hears = || meets(BuffEvent::AbilityStart, tells);
    let (mut b, id, first) = with_group(vec![acts("one", None, &[])], true, vec![]);
    b.put(id, None, hears());
    let paid = costs(&mut b, |b| {
        assert!(b.direct(id, ComponentKey(first + 1), true));
    });
    assert_eq!(paid, [111, 101]);

    // The attack of an operator.
    let (mut b, _, rangers) = neighbours();
    b.put(rangers, None, hears());
    let paid = costs(&mut b, |b| run_for(b, 90));
    assert!(
        !paid.is_empty() && paid.iter().all(|&by| by == 111),
        "{paid:?}"
    );

    // A skill that looks for its targets with its event.
    let mut input = input(&[("char_201_moeshd", 1, (2, 2), 1)]);
    let member = &mut input.squad[0];
    (member.phase, member.skill, member.skill_level) = (1, 1, 1);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 60);
    let id = only(&b);
    fill(&mut b, id);
    b.put(id, None, hears());
    let paid = costs(&mut b, |b| assert!(b.use_skill(id)));
    assert_eq!(paid, [111]);
}

/// 33027F8-280C: a node that does not interrupt the ability is refused within the start of its cast.
#[test]
fn an_ability_does_not_start_itself_again() {
    let (mut b, id, first) = with_group(vec![gives("one")], true, vec![]);
    let own = ComponentKey(first);
    let again = trigger(own, true)
        .but("_notInterruptAbilityIfCasting", true.into())
        .but("_useCastResult", true.into());
    let nodes = vec![again, cost(1)];
    b.put(
        id,
        None,
        with(buff("again", &[]), &[(BuffEvent::AbilityStart, nodes)]),
    );
    let from = b.trace().unwrap().len();
    let paid = costs(&mut b, |b| {
        assert!(b.direct(id, own, true));
        run_for(b, 5);
    });
    assert!(paid.is_empty(), "{paid:?}");
    let buffs = super::side_tests::buffs(&b);
    let rows = b.trace().unwrap()[from..].iter();
    let on = rows.filter(
        |r| matches!(&r.event, Event::BuffOn { buff: buff @ 1.., .. } if buffs[buff].1 == "one"),
    );
    assert_eq!(on.count(), 1);
}

/// Cardigan with an action that meets her at the event of its clip, and what she hears of its spell.
fn acting(start: AbilityBuff) -> (BattleController, InstanceId, ComponentKey) {
    let (mut b, id, first) = with_group(vec![acts("one", Some(0.28), &[])], true, vec![]);
    b.put(id, None, start);
    let heard = [
        (BuffEvent::BeforeAbilitySpellOn, 17),
        (BuffEvent::AbilitySpellOn, 18),
        (BuffEvent::AbilityCastOnTarget, 19),
    ];
    b.put(id, None, pays("hears", &heard));
    (b, id, ComponentKey(first))
}

/// 268DEEC runs whatever has become of the cast: one that ends as it starts (268B8A8) still brings the
/// events of its spell, but those that it was cast on are forgotten (268E4B8).
#[test]
fn a_cast_that_ends_as_it_starts_still_has_a_spell_on_no_one() {
    let (mut b, id, own) = acting(meets(BuffEvent::AbilityStart, |b, id, ability| {
        b.cut(id, ability);
    }));
    let paid = costs(&mut b, |b| {
        assert!(b.direct(id, own, true));
        assert!(!b.part(id, own.0).cast.active);
        run_for(b, 40);
    });
    assert_eq!(paid, [17, 18]);
}

/// 268DDB8 comes before event 16 and 268DF14 after it: a cast within the start of another does not stop
/// that, and both reach the target.
#[test]
fn a_cast_within_the_start_of_another_runs_beside_it() {
    let (mut b, id, own) = acting(pays("", &[]));
    let nodes = vec![finish_buff(), trigger(own, true)];
    let again = with(buff("again", &[]), &[(BuffEvent::AbilityStart, nodes)]);
    b.put(id, None, again);
    let paid = costs(&mut b, |b| {
        assert!(b.direct(id, own, true));
        run_for(b, 40);
    });
    assert_eq!(paid, [17, 18, 19, 17, 18, 19]);
    let a = b.part(id, own.0);
    assert!(!a.cast.active && !b.host_running(a.host));
}

/// 268DB40 and 26FB5C8: an operator that is recycled as it enters ATTACK keeps the state until the change is
/// over, so its cast goes on, but no coroutine starts on what is recycled.
#[test]
fn a_unit_that_is_recycled_as_it_casts_waits_for_nothing() {
    let (mut b, spot) = crowd();
    b.request_state(spot, StateMachine::DEFAULT);
    let kills = meets(BuffEvent::AbilityStart, |b, id, _| {
        b.finish_me(id, Reason::Other);
        assert!(b.instance_uid(id) == 0 && b.unit(id).machine.is_running());
    });
    b.put(spot, None, kills);
    run_for(&mut b, 200);
    assert_eq!(b.operators().count(), 0);
}

/// A unit that leaves as a cast of it starts takes the cast with it.
#[test]
fn owner_leaving_on_start_does_not_undo_cast_success() {
    let (mut b, id, own) = acting(meets(BuffEvent::AbilityStart, |b, id, _| {
        struck(b, None, id, Fp::from(100_000), DamageType::Physical);
    }));
    let paid = costs(&mut b, |b| {
        assert!(b.direct(id, own, true));
        run_for(b, 40);
    });
    assert!(paid.is_empty(), "{paid:?}");
}
