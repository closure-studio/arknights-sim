//! Package b2 action nodes.
use super::{Site, one_of, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, By, Reason,
    ability::Channel,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Check {
    /// AssignSkinIdToBlackboard (Execute 3197804).
    Skin(String),
    /// SetDisableClickCharacterInfo (Execute 334635C) only changes a mask of the UI (2B6EBE0).
    Click,
    /// FilterCharacterLastDeathReason (Execute 32F4E78).
    LastDeath(Option<Reason>),
    /// FilterIsDummy (Execute 32E2694).
    Dummy,
}
#[derive(Debug)]
struct OnCharacter(Target, Check);

pub(in crate::parts) fn skin_id(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = o.string("_skinIdBlackboardKey")?.into();
    Ok(Box::new(OnCharacter(
        target(o, "_targetType")?,
        Check::Skin(key),
    )))
}
pub(in crate::parts) fn disable_click(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    one_of(
        o,
        "_reasonMask",
        &[
            ("OWNER_SETTING", ()),
            ("FOG", ()),
            ("SANDBOX", ()),
            ("RACING", ()),
            ("RUNE", ()),
        ],
        Data("require one reason"),
    )?;
    o.bool("_enabled")?;
    Ok(Box::new(OnCharacter(target(o, "_target")?, Check::Click)))
}
pub(in crate::parts) fn last_death(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let reason = super::condition::finish_reason(o)?;
    Ok(Box::new(OnCharacter(
        target(o, "_characterType")?,
        Check::LastDeath(reason),
    )))
}
pub(in crate::parts) fn dummy(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnCharacter(target(o, "_target")?, Check::Dummy)))
}

impl ActionNode for OnCharacter {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 3197938, 3346490, 32F4FAC, 32E27C8.
        let Some(id) = b.operator(s, self.0) else {
            return false;
        };
        match &self.1 {
            Check::Skin(key) => {
                let member = &b.character_data(id).member;
                // A header leaves a built-in skin out; charSkins names it by the phase that brings it.
                let skin = member.skin.clone().unwrap_or_else(|| {
                    let number = if member.phase == 2 { 2 } else { 1 };
                    format!("{}#{number}", member.character)
                });
                b.write(board, key, Value::String(skin));
                true
            }
            Check::Click => true,
            Check::LastDeath(reason) => b.shared(id).last_reason == *reason,
            Check::Dummy => b.unit(id).dummy,
        }
    }
}

/// StackByBuffStart (Execute 31B1BA8, allowedSource 31B1B40).
#[derive(Debug)]
struct StackByBuffStart {
    target: Target,
    max: String,
    current: String,
}
pub(in crate::parts) fn stack_by_start(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(StackByBuffStart {
        target: target(o, "_target")?,
        max: o.string("_maxStackKey")?.into(),
        current: o.string("_curStackKey")?.into(),
    }))
}
impl ActionNode for StackByBuffStart {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(own), Some(id), Some(source)) = (
            s.buff,
            b.action_target(s, self.target),
            b.action_target(s, Target::BuffSource),
        ) else {
            return false;
        };
        let Some(data) = b.unit(own.target).buffs.data(own.uid) else {
            return false;
        };
        // 27532D0: the first enabled one can be the new buff itself.
        let first = b
            .enabled_buffs(id, &data.key, By::Only(Some(source)))
            .next();
        let Some(first) = first else { return false };
        let board = |buff: crate::engine::BuffId| b.unit(buff.target).buffs.board(buff.uid);
        let max = b.board(board(own)).int(&self.max).unwrap_or(0);
        let to = board(first).cloned();
        let now = b.board(to.as_ref()).int(&self.current).unwrap_or(0);
        let count = now.wrapping_add(1).min(max);
        b.write(to.as_ref(), &self.current, Value::Number(count as f32));
        // 274174C with force: an exhausted trigger count does not stop it.
        if b.unit(first.target).buffs.can_trigger(first.uid, true) {
            b.trigger_buff(first);
        }
        true
    }
}

/// UpdateAttackSelectorByBlackboard (Execute 319A2BC, allowedSource 319A254).
#[derive(Debug)]
struct UpdateAttackSelector {
    target: Target,
    mode: i32,
    key: String,
    default: Value,
}
pub(in crate::parts) fn attack_selector(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let default = if o.bool("_useNumberValue")? {
        o.ignore(Unused::Native, &["_defaultStr"]);
        Value::Number(o.int("_defaultNum")? as f32)
    } else {
        o.ignore(Unused::Native, &["_defaultNum"]);
        let text = o.get("_defaultStr")?.nullable_string()?;
        Value::String(text.unwrap_or_default().into())
    };
    Ok(Box::new(UpdateAttackSelector {
        target: target(o, "_targetType")?,
        mode: o.int("_modeIndex")?,
        key: o.string("_blackboardKey")?.into(),
        default,
    }))
}
impl ActionNode for UpdateAttackSelector {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let id = b.action_target(s, self.target);
        // 319A408, 319A41C, 319A434.
        let Some(id) = id
            .filter(|&id| b.any_unit(id).is_some() && b.has_channel(id, Channel::Attack))
            .filter(|_| board.is_some_and(|board| !b.boards.get(board).entries().is_empty()))
        else {
            return false;
        };
        let values = b.board(board);
        let value = match &self.default {
            Value::Number(_) => values.int(&self.key).map(|n| Value::Number(n as f32)),
            Value::String(_) => values
                .text(&self.key)
                .map(|text| Value::String(text.into())),
        };
        let value = value.unwrap_or_else(|| self.default.clone());
        // 2BD1038 and 2BD12E0: every mode below zero, else the one with this index, if there is one.
        for i in 0..b.unit(id).modes.len() {
            if self.mode >= 0 && self.mode as usize != i {
                continue;
            }
            // 2BD1188 and 2BD1430.
            if let Some(a) = b.unit(id).modes[i].attack.clone() {
                b.assign_ability_board(&a, &self.key, value.clone());
                b.update_selector(&a);
            }
        }
        true
    }
}
