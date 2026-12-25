//! Nodes that act on a unit, its skill or its abilities.
use super::{Comes, Site, admit, key, require, wants};
use crate::engine::{BlackboardValue, Fp};
use crate::entity::{BuffEvent, Node};
use crate::parts::buff::force;
use crate::read::Rule::{Abilities, Nodes};
use crate::read::{Object, Result, Unused};

/// The entry of a board that names a mode.
pub(crate) const MODE: &str = "mode";

const GIVEN: &str = "require the start of a buff that an ability gives";

/// Knockback 327A3D8.
pub(in crate::parts) fn knockback(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    let admitted = site.comes == Comes::Push;
    admit(
        node,
        admitted,
        "require a buff of a hit that ends with its start",
    );
    let forces = site.t.check_forces(site.user.log);
    let wants = wants! {
        "_source": "\"SOURCE\"",
        "_target": "\"TARGET\"",
        "_useSourceDirection": "false",
    };
    require(node, wants);
    // Only with the direction of the source.
    node.ignore(Unused::Native, &["_decreaseForceLevelWhenNotInDirection"]);
    let force = node.judge(|f| force(f, site.board));
    forces?;
    Ok(Node::Knockback(force?))
}

/// ModifyCost 31D48D8. It reads the entry as an int (4352884).
pub(in crate::parts) fn modify_cost(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::TargetKilled;
    admit(node, admitted, "require ON_TARGET_KILLED");
    require(node, wants! { "_sourceType": "\"BUFF_OWNER\"" });
    // Whether the number shows.
    let shows = &["_forceToDisplayNumber", "_forceToDisplayNegativeNumber"];
    node.ignore(Unused::Battle, shows);
    let key = key(node, "_blackboardKey")?;
    let cost = site.entry(node, key, 0.)?;
    if cost != Fp::from(cost.as_int()) {
        let rule = Nodes("require an integer");
        return Err(node.reject(&format!("blackboard[{key}]"), rule));
    }
    Ok(Node::ModifyCost(cost.as_int()))
}

/// SwitchMode 31D7184. The start switches to the mode of the board, and the finish back to the default
/// one. Only that of a buff which an ability gives restarts the state; the finish of one can come as its
/// unit leaves, which has none any more (2BCEEB4).
pub(in crate::parts) fn switch_mode(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let held = matches!(site.comes, Comes::Cast | Comes::Given);
    let rule = "require the start or the end of a buff that a skill or an ability gives";
    admit(node, site.edge() && held, rule);
    require(node, wants! { "_targetType": "\"TARGET\"" });
    let restart = node.get("_restartFSM");
    let index = node.get("_modeIndex");
    if site.event == BuffEvent::Finish {
        require(node, wants! { "_restoreDefault": "true" });
        // It restores the default mode.
        node.ignore(Unused::Native, &["_loadModeFromBlackboard"]);
        let restart = restart?;
        restart.check(!restart.bool()?, Nodes("require false"));
        return Ok(Node::SwitchMode {
            mode: None,
            restart: false,
        });
    }
    let wants = wants! {
        "_restoreDefault": "false",
        "_loadModeFromBlackboard": "true",
    };
    require(node, wants);
    let (restart, index) = (restart?, index?);
    let restarts = restart.bool()?;
    restart.check(!restarts || site.given(), Nodes("require false"));
    let mode = usize::try_from(site.entry(node, MODE, index.float()?)?.as_int());
    let mode = mode.map_err(|_| index.reject(Nodes("require the index of a mode")))?;
    if restarts {
        site.stays(node, "_restartFSM");
    }
    if site.comes == Comes::Given {
        site.t.modes.push((index.path, mode));
    }
    Ok(Node::SwitchMode {
        mode: Some(mode),
        restart: restarts,
    })
}

impl Site<'_, '_> {
    fn stays(&self, node: &Object<'_>, field: &str) {
        if self.t.own.enters_state {
            let rule = Abilities("require a skill that does not enter SKILL");
            node.reject(field, rule);
        }
    }
}

/// TriggerAbility 3302554. A cast on a target (`_castDirectly` false) needs one that an ability may
/// refuse, but for an ActiveBuffAbility.
pub(in crate::parts) fn trigger_ability(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.own() && (site.edge() || site.event == BuffEvent::BeforeTrySetHpZero);
    let rule =
        "require the start, the end or ON_BEFORE_TRY_SET_HP_ZERO of a buff on the operator itself";
    admit(node, admitted, rule);
    let wants = wants! {
        "_ownerType": "\"BUFF_OWNER\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_checkCanUseAblityFlag": "false",
        "_useFirstActiveAbility": "false",
        "_useCastResult": "false",
        "_triggerHostAbility": "false",
        "_notInterruptAbilityIfCasting": "false",
    };
    require(node, wants);
    let directly = node.get("_castDirectly");
    let own = node.get("_abilityName")?;
    let name = match site.board.get("ability_name") {
        Some(BlackboardValue::String(name)) => Some(&**name),
        _ => own.nullable_string()?,
    };
    let mut abilities = site.t.own.abilities.as_ref().map_err(|&e| e)?.iter();
    let named = abilities.find(|own| own.name.is_some() && own.name.as_deref() == name);
    let rule = Abilities("require the search name of one ability, which a node can cast");
    let named = named.ok_or_else(|| own.reject(rule));
    let directly = directly?;
    let (named, direct) = (named?, directly.bool()?);
    directly.check(named.buffs || direct, Nodes("require true"));
    Ok(Node::TriggerAbility {
        ability: named.ability,
        directly: direct,
    })
}

/// InterruptCharacterSkill 31D7F24.
pub(in crate::parts) fn interrupt_skill(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    admit(node, site.given(), GIVEN);
    let wants = wants! {
        "_switchOutFromSkillState": "false",
        "_interruptSkillSelf": "false",
        "_charFrom": "\"BUFF_OWNER\"",
        "_resetAbilityCooldown": "false",
        "_resetAbilityCooldownIgnoreAffecting": "false",
    };
    require(node, wants);
    site.stays(node, "$type");
    Ok(Node::InterruptCharacterSkill)
}

/// OnRallyPointLikeReborn 3341D80.
pub(in crate::parts) fn reborn(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    admit(node, site.given(), GIVEN);
    require(node, wants! { "_targetType": "\"TARGET\"" });
    Ok(Node::OnRallyPointLikeReborn)
}

/// ClearCharacterSp 3330C8C.
pub(in crate::parts) fn clear_sp(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Node> {
    admit(node, site.given(), GIVEN);
    let wants = wants! {
        "_forceFlag": "false",
        "_charFrom": "\"BUFF_OWNER\"",
    };
    require(node, wants);
    Ok(Node::ClearCharacterSp)
}

/// SpShowBuff 31C03B4. It has no effect in a battle: it only chooses what the interface shows. Whom it
/// means still decides whether the nodes after it run.
pub(in crate::parts) fn sp_show_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let rule = "require the start or the end of a buff on the operator itself";
    admit(node, site.own() && site.edge(), rule);
    require(node, wants! { "_targetType": "\"BUFF_OWNER\"" });
    let shows = &[
        "_spShowBuffKey",
        "_isSelf",
        "_isSkillCountDown",
        "_advancedShowType",
    ];
    node.ignore(Unused::Battle, shows);
    Ok(Node::SpShowBuff)
}
