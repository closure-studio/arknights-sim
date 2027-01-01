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

// 2A572A0, 2A59260: skchr_texas2_1 ends once more before its owner casts it again after a kill.

use super::node_tests::{act, run};
use serde_json::{Value as Json, json};
