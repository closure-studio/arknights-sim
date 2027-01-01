//! The SP of a unit: SpController (cs 490560), DoApplyModifier 27C2708 and what makes such a modifier.
use super::buff_tests::{flagged, run_for};
use super::flag_tests::masked;
use super::modifier_tests::{brought, does};
use super::node_tests::{Act, act, clear_sp, give, new, run};
use super::skill_tests::{alone, fill, only, replaced, run_to, sp};
use super::talent_tests::{keyed, neighbours, passive};
use super::*;
use crate::engine::modifier::{Modifier, TargetType};
use crate::engine::{Arg, Flag, ObjectPtr, UnitEvent};
use crate::entity::Masks;
use crate::stage::SpSource;
use serde_json::{Value, json};
use std::sync::Mutex;

const SPOT: &str = "char_284_spot";

fn modify(fields: &[(&str, Value)]) -> Act {
    let own = json!({
        "_targetType": "BUFF_OWNER",
        "_modifyByRatio": false,
        "_modifyRatio": 0.0,
        "_modifyByRatioBasedOnCurSP": false,
        "_modifyBySpCost": false,
        "_dontCheckSpType": false,
        "_spMask": "ALL",
        "_forceFlag": false,
        "_dontShowSpUI": false,
        "_modifyValue": 0,
        "_spString": "sp",
        "_isMinis": false,
        "_customModifierKey": "",
    });
    let fields = fields.iter().cloned();
    fields.fold(act("ModifySp", own), |node, (field, value)| {
        node.but(field, value)
    })
}

fn with_ten() -> (BattleController, InstanceId) {
    let mut b = alone(SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    let own = &mut b.unit_mut(id).sp;
    (own.max, own.cost) = (40, 8);
    own.set(Fp::from(10));
    (b, id)
}
