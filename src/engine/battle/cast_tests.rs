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

type Act = fn(&mut BattleController, InstanceId, ComponentKey);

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

fn tells(b: &mut BattleController, id: InstanceId, ability: ComponentKey) {
    let a = b.part(id, ability.0);
    let (casts, runs) = (a.cast.active, !a.cooldown.ready());
    b.modify_cost(None, 100 + i32::from(casts) + 10 * i32::from(runs));
}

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
