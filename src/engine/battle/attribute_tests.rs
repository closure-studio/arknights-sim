//! Chapter 12 and appendix C.1 of P5_BATTLE_FRAMEWORK.md: the values of the attributes, who changes them and
//! what follows a change.
use super::buff_group_tests::{looks, object};
use super::buff_service_tests::alone;
use super::buff_tests::{buff, run_for};
use super::event_tests::{costs, pays};
use super::node_tests::{Act, act, run};
use super::skill_tests::{alone as unhindered, only};
use super::talent_tests::neighbours;
use super::{BattleController, Reason};
use crate::engine::{BuffEvent, BuffId, FIXED_DELTA_TIME_FP, Fp, InstanceId};
use crate::entity::{AbilityBuff, Attribute, Operation, OverrideType};
use Attribute::{Atk, BlockCnt, Def, DefPenetrate, MassLevel, MaxHp, ResPenetrate, RespawnTime};
use Operation::{Addition, FinalAddition, FinalScaler, Multiplier};
use serde_json::json;

fn changes(key: &str, changes: &[(Attribute, Operation, f32)]) -> AbilityBuff {
    alone(key).like(buff(key, changes))
}

fn get(b: &BattleController, id: InstanceId, attribute: Attribute) -> Fp {
    b.unit(id).get(attribute)
}

fn stacking(mut own: AbilityBuff) -> AbilityBuff {
    let data = own.edit();
    data.alone = false;
    data.limits.kind = OverrideType::Stack;
    data.limits.most = -1;
    own
}

fn range(attribute: &str, ends: Option<(&str, &str)>) -> Act {
    let (min, max) = ends.unwrap_or_default();
    let fields = json!({
        "_targetType": "BUFF_OWNER",
        "_attributeType": attribute,
        "_doClear": ends.is_none(),
        "_minValueKey": min,
        "_maxValueKey": max,
        "_refresh": true,
    });
    act("ModifyAttributeDataRangeOverride", fields)
}

fn looked(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<i32> {
    looked_at(b, |b, own| look(b, own, MassLevel), act)
}

fn look(b: &mut BattleController, own: BuffId, attribute: Attribute) {
    let last = b.unit(own.target).attributes.cached(attribute);
    b.modify_cost(None, last.as_int());
    let now = get(b, own.target, attribute);
    b.modify_cost(None, now.as_int());
    assert_eq!(b.unit(own.target).attributes.cached(attribute), now);
}

fn looked_at(
    b: &mut BattleController,
    look: fn(&mut BattleController, BuffId),
    act: impl FnOnce(&mut BattleController),
) -> Vec<i32> {
    let rangers = b.operators().nth(1).unwrap().0;
    let looks = looks("looks", BuffEvent::BlockCntChange, look);
    let looks = b.bring(rangers, None, looks).unwrap();
    let seen = costs(b, act);
    b.remove_buff(looks);
    seen
}

fn heavier() -> AbilityBuff {
    let both = [(BlockCnt, Addition, 1.), (MassLevel, Addition, 10.)];
    stacking(changes("own", &both))
}

fn overwrite(attribute: &str) -> Act {
    let fields = json!({
        "_targetType": "BUFF_OWNER",
        "_attributeType": attribute,
        "_valueKey": "raw",
    });
    act("UpdateAttributeRawData", fields)
}
