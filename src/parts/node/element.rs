//! Nodes that change what a unit has beside its HP: the shield, the HP that it can owe and its elements.
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Fp, Modifier, ObjectPtr};
use crate::entity::{ELEMENTS, Element};
use crate::read::Rule::Data;
use crate::read::{Object, Result};

/// What a unit can have, as a share of its maximum HP.
#[derive(Clone, Copy, Debug)]
enum Limit {
    /// SetCharacterMaxEs 3216CD4.
    Shield,
    /// SetMaxMinusHpRatio 3332824.
    Debt,
}

/// Writes a share, that of the board if it is there. What the unit has stays until the next write of it.
#[derive(Debug)]
struct SetLimit {
    limit: Limit,
    target: ActionTargetType,
    key: String,
    absent: f32,
}

pub(in crate::parts) fn set_max_es(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, absent) = (target(node, "_targetType"), node.float("_maxEsRatio"));
    let key = optional_key(node, "_blackboardKey");
    Ok(Box::new(SetLimit {
        limit: Limit::Shield,
        target: target?,
        key: key?.unwrap_or_else(|| "max_es_ratio".into()),
        absent: absent?,
    }))
}

pub(in crate::parts) fn set_max_minus_hp(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, absent) = (target(node, "_targetType"), node.float("_value"));
    Ok(Box::new(SetLimit {
        limit: Limit::Debt,
        target: target?,
        key: "max_minus_hp_ratio".into(),
        absent: absent?,
    }))
}

impl ActionNode for SetLimit {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let share = battle.fp(board, &self.key, self.absent);
        match self.limit {
            Limit::Shield => battle.set_max_es(id, share),
            Limit::Debt => {
                battle.set_max_minus_hp(id, share);
                true
            }
        }
    }
}

/// ApplyFixedElementDamage 32357C0.
#[derive(Debug)]
struct ApplyFixedElementDamage {
    element: Element,
    source: ActionTargetType,
    target: ActionTargetType,
    /// Without one, or without its entry, it is a damage of zero.
    value: Option<String>,
    scale: Option<String>,
    /// `_allowNoSourceDamage`.
    sourceless: bool,
    /// `_isEnvDamage`.
    environment: bool,
    /// `_calculateDamage`: whether the target resists.
    resisted: bool,
}

const NAMES: [(&str, Element); 5] = [
    ("SANITY", Element::Sanity),
    ("WATER", Element::Water),
    ("FIRE", Element::Fire),
    ("DARK", Element::Dark),
    ("ANGER", Element::Anger),
];
/// `statusResistable` and two more enums have one byte, and were exported as four.
const EXPORT: &str =
    "require another export of buff_table.json, whose buffs come as the element breaks";

pub(in crate::parts) fn element_damage(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    node.reject("$type", Data(EXPORT));
    let rule = Data("require an ElementType");
    let element = one_of(node, "_elementType", &NAMES, rule);
    let (source, target) = (target(node, "_sourceType"), target(node, "_targetType"));
    let (value, scale) = (
        optional_key(node, "_damageValueKey"),
        optional_key(node, "_damageScaleKey"),
    );
    let (sourceless, environment, resisted) = (
        node.bool("_allowNoSourceDamage"),
        node.bool("_isEnvDamage"),
        node.bool("_calculateDamage"),
    );
    Ok(Box::new(ApplyFixedElementDamage {
        element: element?,
        source: source?,
        target: target?,
        value: value?,
        scale: scale?,
        sourceless: sourceless?,
        environment: environment?,
        resisted: resisted?,
    }))
}

impl ActionNode for ApplyFixedElementDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, self.source);
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        if source.is_none() && !self.sourceless {
            return false;
        }
        let element = match battle.board(board).int("element_type") {
            None => Some(self.element),
            Some(own) => ELEMENTS.into_iter().find(|&element| element as i32 == own),
        };
        let Some(element) = element else {
            return false;
        };
        let entry = |key: &Option<String>, absent| match key {
            Some(key) => battle.fp(board, key, absent),
            None => Fp::from_float(absent),
        };
        let mut value = entry(&self.value, 0.) * entry(&self.scale, 1.);
        if self.resisted {
            value = battle.unit(target).resisted_element(value);
        }
        let mut damage = battle.element_damage(value, element, source, target);
        if self.environment {
            damage.flags |= Modifier::IS_ENVIRONMENT_ELEMENT_DAMAGE;
        }
        battle.apply_modifier(target, &mut damage, false);
        true
    }
}

/// ApplyElementHeal 326152C, of every element.
#[derive(Debug)]
struct ApplyElementHeal {
    target: ActionTargetType,
    /// `_isCont`.
    continuous: bool,
    /// `_maxEpHeal`: the whole maximum instead of `ep_heal_ratio` times the attack of the source.
    whole: bool,
}

pub(in crate::parts) fn element_heal(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_healTarget");
    let (continuous, whole) = (node.bool("_isCont"), node.bool("_maxEpHeal"));
    let whole = whole?;
    if !whole && site.board.number("ep_heal_ratio").is_none() {
        // The node keeps the ratio of whichever buff has run it last (32616FC).
        let rule = Data("require a ratio, without which that of another buff counts");
        node.reject("blackboard[ep_heal_ratio]", rule);
    }
    Ok(Box::new(ApplyElementHeal {
        target: target?,
        continuous: continuous?,
        whole,
    }))
}

impl ActionNode for ApplyElementHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        // 326169C: no attack is kept for one without a source.
        let (Some(target), Some(source)) = (target, snapshot.source) else {
            return false;
        };
        let value = if self.whole {
            battle.unit(target).max_ep()
        } else {
            battle.unit(source).atk() * battle.fp(board, "ep_heal_ratio", 1.)
        };
        let [source, own] = [source, target].map(|id| ObjectPtr::new(battle, id));
        let mut heal = Modifier::element_heal(value, Some(source), own);
        if self.continuous {
            heal.flags |= Modifier::IS_CONTINUOUS;
        }
        battle.apply_modifier(target, &mut heal, false)
    }
}

/// ReduceEpBreakCooldownDuration 3301098.
#[derive(Debug)]
struct ReduceBreak {
    target: ActionTargetType,
    key: Option<String>,
}

pub(in crate::parts) fn reduce_break(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, key) = (
        target(node, "_target"),
        optional_key(node, "_durationSecondsKey"),
    );
    Ok(Box::new(ReduceBreak {
        target: target?,
        key: key?,
    }))
}

impl ActionNode for ReduceBreak {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let (Some(target), Some(key)) = (target, &self.key) else {
            return false;
        };
        let seconds = battle.fp(board, key, 0.);
        battle.reduce_break(target, seconds)
    }
}
