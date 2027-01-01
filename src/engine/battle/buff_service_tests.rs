//! What the nodes ask of the buffs of a unit and do to them, each by its own filters. Loading refused every
//! node here as a missing part, and none of these services was there.
use super::BattleController;
use super::buff_tests::{buff, flagged, run_for, struck, stunning};
use super::event_tests::{costs, pays};
use super::node_tests::{Act, act, cost, derive, finish_buff, new, refused, run, run_as, with};
use super::talent_tests::{keyed, neighbours, passive, uids};
use crate::engine::action::BUFF;
use crate::engine::context::Snapshot;
use crate::engine::{BlackboardValue, BuffEvent, BuffId, FIXED_DELTA_TIME_FP, Fp, InstanceId};
use crate::entity::{
    AbilityBuff, Attribute, DamageType, Flag, Limits, Operation, OverrideType, Trigger,
};
use serde_json::{Value, json};
use std::sync::Arc;

const NOBODY: &str = "PROJECTILE_SOURCE";
const OWN: &str = "BUFF_OWNER";

fn finish(target: &str, key: &str) -> Act {
    let fields = json!({
        "_targetType": target,
        "_buffKey": key,
        "_loadFromBlackboard": false,
        "_finishHostBuff": false,
        "_decCntIfStack": false,
        "_decCnt": 1,
        "_decCntKey": null,
        "_updateOverrideMap": true,
        "_excludeThisBuff": false,
        "_checkBuffSource": false,
        "_sourceType": "BUFF_SOURCE",
        "_alsoClearNullSource": false,
    });
    act("FinishBuffsById", fields)
}

pub(super) fn alone(key: &str) -> AbilityBuff {
    pays(key, &[])
}

pub(super) fn stacking(key: &str) -> AbilityBuff {
    let mut own = alone(key);
    let data = own.edit();
    data.alone = false;
    data.limits = Limits {
        kind: OverrideType::Stack,
        most: -1,
        valid: -1,
    };
    own
}

struct Scene {
    b: BattleController,
    rangers: InstanceId,
    own: [u32; 3],
}

fn scene() -> Scene {
    let (mut b, croissant, rangers) = neighbours();
    let own = [Some(croissant), Some(rangers), None];
    let own = own.map(|source| b.put(rangers, source, alone("own")));
    b.put(rangers, Some(rangers), alone("other"));
    Scene { b, rangers, own }
}

fn counted() -> (BattleController, InstanceId, [u32; 4]) {
    let Scene {
        mut b,
        rangers,
        own,
    } = scene();
    let stack = || {
        let mut own = stacking("stack");
        own.edit().limits.valid = 2;
        own
    };
    let first = b.put(rangers, Some(rangers), stack());
    (0..4).for_each(|_| assert_eq!(b.put(rangers, None, stack()), 0));
    (b, rangers, [first, own[0], own[1], own[2]])
}

fn pay() -> Act {
    cost(0).but("_blackboardKey", "x".into())
}
