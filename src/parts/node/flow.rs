//! Nodes that only decide which nodes run after them.
use super::{Site, admit, list, require, wants};
use crate::engine::BuffEvent;
use crate::entity::Node;
use crate::read::Rule::Nodes;
use crate::read::{Object, Result, Unused};

/// The branches of IfElse.
pub(crate) const THEN: &str = "_succeedNodes";
pub(crate) const OTHERWISE: &str = "_failNodes";

/// AlwaysNext 32E2C0C.
pub(in crate::parts) fn always_next(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Node> {
    Ok(Node::AlwaysNext)
}

/// IfNot 32E3D50.
pub(in crate::parts) fn if_not(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Node> {
    Ok(Node::IfNot)
}

/// IfElse 32E3520 with CheckUnitCurrentMode 32F3D04.
pub(in crate::parts) fn if_else(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    use super::Comes;
    admit(
        node,
        site.comes != Comes::Push,
        "require a buff that does not end with its start",
    );
    let mode = node.get("_conditionNode").and_then(|condition| {
        let mut condition = condition.object()?;
        let class = condition.get("$type")?;
        let rule = "require \"Torappu.Battle.Action.Nodes+CheckUnitCurrentMode, Assembly-CSharp\"";
        let known =
            class.value == "Torappu.Battle.Action.Nodes+CheckUnitCurrentMode, Assembly-CSharp";
        class.require(known, Nodes(rule))?;
        let wants = wants! {
            "_targetType": "\"BUFF_OWNER\"",
            "_loadCurModeBbKey": "\"\"",
        };
        require(&mut condition, wants);
        let index = condition.get("_checkCurModeIndex");
        condition.close();
        let index = index?;
        let mode = usize::try_from(index.int()?);
        mode.map_err(|_| index.reject(Nodes("require the index of a mode")))
    });
    let mut branch = |name| list(node.get(name)?, site);
    let (then, otherwise) = (branch(THEN), branch(OTHERWISE));
    Ok(Node::IfMode {
        mode: mode?,
        then: then?,
        otherwise: otherwise?,
    })
}

/// IfTarget 32E4734.
pub(in crate::parts) fn if_target(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let admitted = site.event == BuffEvent::CalculateDamage;
    admit(node, admitted, "require ON_CALCULATE_DAMAGE");
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_motionMask": "\"FLY_ONLY\"",
        "_checkTargetAlive": "false",
        "_checkApplyWay": "false",
        "_checkTargetUnitType": "false",
        "_checkTargetFree": "false",
        "_checkMotionTargetFree": "false",
    };
    require(node, wants);
    // Each only under its flag above.
    node.ignore(Unused::Native, &["_applyWay", "_unitType"]);
    Ok(Node::IfFlies)
}

/// CheckBlocked 32EFBF8. It asks for the token whatever it asks of the source (32F00F0).
pub(in crate::parts) fn check_blocked(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::CalculateDamage;
    admit(node, admitted, "require ON_CALCULATE_DAMAGE");
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_checkBlockedBySource": "false",
        "_checkBlockedBySourceToken": "false",
        "_checkBlockedCount": "false",
    };
    require(node, wants);
    // Only under the two flags of the source.
    node.ignore(Unused::Native, &["_sourceType"]);
    Ok(Node::IfBlocked)
}

/// VertifyTarget 32F6DDC.
pub(in crate::parts) fn verify_target(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::TakeDamage;
    admit(node, admitted, "require ON_TAKE_DAMAGE");
    let wants = wants! {
        "_source": "\"MODIFIER_TARGET\"",
        "_target": "\"MODIFIER_SOURCE\"",
    };
    require(node, wants);
    target_options(node, wants! { "targetMotion": "\"ALL\"" })?;
    Ok(Node::VerifyTarget)
}

/// The TargetOptions 2B25538 of `node`: any enemy, with this motion.
pub(super) fn target_options(node: &mut Object<'_>, motion: &[super::Want]) -> Result<()> {
    let mut options = node.get("_targetOptions")?.object()?;
    require(&mut options, motion);
    let wants = wants! {
        "targetSide": "\"ENEMY\"",
        "targetCategory": "\"DEFAULT\"",
        "enableAdvancedOptions": "true",
        "ignoreTargetFree": "false",
        "onlyIgnoreSomeOfTargetFreeCase": "false",
        "ignoreAllyTargetFree": "false",
        "ignoreHealFree": "false",
        "ignoreMotionMode": "false",
        "ignoreTargetSide": "false",
        "excludeSomeAbnormalFlags": "false",
        "containSomeAbnormalFlags": "false",
        "excludedBuffKeys": "null",
        "purposeMask": "\"NONE\"",
        "professionMask": "\"NONE\"",
        "checkUnitType": "false",
    };
    require(&mut options, wants);
    // Each only under its flag above (2B256B8, 2B25754, 2B25610).
    let unused = &[
        "abnormalFlag",
        "abnormalCombo",
        "excludeAbnormalFlag",
        "containAbnormalFlag",
        "unitTypeMask",
    ];
    options.ignore(Unused::Native, unused);
    options.close();
    Ok(())
}

/// IsConsumerOfTrySetHpZeroModifier 32796BC.
pub(in crate::parts) fn is_consumer(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::PostTrySetHpZero;
    admit(node, admitted, "require ON_POST_TRY_SET_HP_ZERO");
    Ok(Node::IsConsumerOfTrySetHpZeroModifier)
}
