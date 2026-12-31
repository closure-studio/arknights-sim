//! The nodes that ask for the data of a character, keep it in the board of an ability, or withdraw whoever has the same.
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{BattleController, Blackboard, BlackboardValue};
use crate::entity::AbilityRef;
use crate::read::{Object, Result, Rule::Data};
use crate::stage::Member;

type Node = Result<Box<dyn ActionNode>>;

/// InfoType: whether it is the unique id, as text (UInt2Str), and not the id.
pub(super) fn unique(o: &mut Object<'_>) -> Result<bool> {
    let known = [("ID", false), ("UNIQUE_ID", true)];
    one_of(o, "_infoType", &known, Data("require ID or UNIQUE_ID"))
}
pub(super) fn info(member: &Member, unique: bool) -> String {
    match unique {
        true => member.card.to_string(),
        false => member.character.clone(),
    }
}
/// TryFindFirstAttachedAbility of a unit. An empty name finds none.
pub(super) fn named(
    b: &BattleController,
    s: &Snapshot,
    who: Target,
    name: Option<&String>,
) -> Option<AbilityRef> {
    let id = b.action_target(s, who);
    let id = id.filter(|&id| b.any_unit(id).is_some())?;
    b.named_ability(id, name?)
}

/// CheckCharacterData 32D9298.
#[derive(Debug)]
struct Check {
    target: Target,
    predefined: bool,
    /// Whether the board has to name an alias.
    named: bool,
    /// `_filterAliasFixed`: no alias is compared.
    fixed: bool,
}
pub(in crate::parts) fn check(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Check {
        target: target(o, "_target")?,
        predefined: o.bool("_filterPredefine")?,
        named: o.bool("_filterAlias")?,
        fixed: o.bool("_filterAliasFixed")?,
    }))
}
impl ActionNode for Check {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, self.target) else {
            return false;
        };
        if self.predefined && !b.character(id).predefined {
            return false;
        }
        let wanted = match self.named.then(|| b.board(board).text("alias")) {
            Some(None) => return false,
            Some(Some(alias)) => alias,
            // 32D9418: the empty text, which no character has as its alias.
            None => "",
        };
        self.fixed || !wanted.is_empty() && b.character_data(id).alias == wanted
    }
}

/// SetCharacterInfoToAbilityBlackboardAsKey 33020E4.
#[derive(Debug)]
struct SetInfo {
    source: Target,
    target: Target,
    ability: Option<String>,
    unique: bool,
    value: f32,
    clear: bool,
}
pub(in crate::parts) fn set(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(SetInfo {
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ability: optional_key(o, "_abilityName")?,
        unique: unique(o)?,
        value: o.float("_value")?,
        clear: o.bool("_clearBeforeInsert")?,
    }))
}
impl ActionNode for SetInfo {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, self.target) else {
            return false;
        };
        let Some(a) = named(b, s, self.source, self.ability.as_ref()) else {
            return false;
        };
        let board = b.ability(&a).board.clone();
        if self.clear {
            *b.boards.get_mut(&board) = Blackboard::default();
        }
        let key = info(&b.character_data(id).member, self.unique);
        b.write(Some(&board), &key, BlackboardValue::Number(self.value));
        true
    }
}

/// WithdrawAlltheSameExcludeSource 31D8854.
#[derive(Debug)]
struct WithdrawOthers {
    source: Target,
    skip_reborn: bool,
}
pub(in crate::parts) fn withdraw_others(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(WithdrawOthers {
        source: target(o, "_source")?,
        skip_reborn: o.bool("_skipReborn")?,
    }))
}
impl ActionNode for WithdrawOthers {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let Some(source) = source.filter(|&id| b.any_unit(id).is_some()) else {
            return false;
        };
        let units = b.tables().all().to_vec();
        for &id in &units {
            if id == source || b.unit_key(id) != b.unit_key(source) {
                continue;
            }
            // 31D8A54: the source, which is there, becomes noSource.
            b.suicide(id, true, self.skip_reborn);
            // 31D89DC: the list itself is walked.
            if b.tables().all() != units {
                b.refuse_enumeration("WithdrawAlltheSameExcludeSource", b.instance_uid(source));
                return false;
            }
        }
        true
    }
}
