//! Package b5 action nodes.
use super::{Site, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Fields, Object, Result, Unused};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Read {
    Text(String),
    Float,
    Integer,
}

/// AssignAbilityBlackboard (Execute 31A7768).
#[derive(Debug)]
struct AssignAbilityBlackboard {
    target: Target,
    /// None for that of the skill.
    ability: Option<String>,
    key: String,
    read: Read,
    to: String,
}

pub(in crate::parts) fn assign_ability_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let ability = if node.bool("_useSkillAbility")? {
        node.ignore(Unused::Native, &["_abilityName"]);
        None
    } else {
        Some(optional_key(node, "_abilityName")?.unwrap_or_default())
    };
    let read = if node.bool("stringValue")? {
        node.ignore(Unused::Native, &["_floatValue"]);
        Read::Text(node.word("_defaultValue")?.unwrap_or_default())
    } else {
        node.ignore(Unused::Native, &["_defaultValue"]);
        if node.bool("_floatValue")? {
            Read::Float
        } else {
            Read::Integer
        }
    };
    Ok(Box::new(AssignAbilityBlackboard {
        target: target(node, "_targetType")?,
        ability,
        key: optional_key(node, "_blackboardKey")?.unwrap_or_default(),
        read,
        to: optional_key(node, "_targetBlackboardKey")?.unwrap_or_default(),
    }))
}

impl ActionNode for AssignAbilityBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let ability = target.and_then(|id| match &self.ability {
            None => battle.has_skill(id).then(|| battle.main_skill(id)),
            Some(name) => battle
                .any_unit(id)
                .filter(|_| !name.is_empty())
                .and_then(|_| battle.named_ability(id, name)),
        });
        let Some(ability) = ability.filter(|_| !self.key.is_empty() && !self.to.is_empty()) else {
            return false;
        };
        let from = battle.board(Some(&battle.ability(&ability).board));
        let value = match &self.read {
            Read::Text(default) => Value::String(from.text(&self.key).unwrap_or(default).into()),
            Read::Float => Value::Number(from.number(&self.key).unwrap_or(0.)),
            Read::Integer => Value::Number(from.int(&self.key).unwrap_or(0) as f32),
        };
        battle.write(board, &self.to, value);
        true
    }
}

/// AssignMapPositionToBlackboard (Execute 3335850).
#[derive(Debug)]
struct AssignMapPositionToBlackboard {
    target: Target,
    x: String,
    y: String,
}

pub(in crate::parts) fn assign_map_position_to_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(AssignMapPositionToBlackboard {
        target: target(node, "_targetType")?,
        x: node.string("_XKey")?.into(),
        y: node.string("_YKey")?.into(),
    }))
}

impl ActionNode for AssignMapPositionToBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let (x, y) = battle.ability_position(id);
        battle.write(board, &self.x, Value::Number(x));
        battle.write(board, &self.y, Value::Number(y));
        true
    }
}

/// NightmareShowBuff (Execute 31C0678): what it sets on the unit is read by the HUD alone.
#[derive(Debug)]
struct NightmareShowBuff(Target);

pub(in crate::parts) fn nightmare_show_buff(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    node.ignore(Unused::Battle, &["_nightmareBuffKey", "_isSelf"]);
    Ok(Box::new(NightmareShowBuff(target(node, "_targetType")?)))
}

impl ActionNode for NightmareShowBuff {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.0);
        target.is_some_and(|id| battle.any_unit(id).is_some())
    }
}
