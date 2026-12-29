//! AddAbilityBlackboard writes one numeric entry of an attached ability.
use super::{Site, one_of, optional_key};
use crate::engine::{
    BattleController, BlackboardValue,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::read::{Object, Result, Rule::Data, Unused};

#[derive(Debug)]
struct Add {
    owner: ActionTargetType,
    name: String,
    key: String,
    by: Option<String>,
    from_event: bool,
    overwrite: bool,
    minus: bool,
    limit: Option<(Option<String>, f32)>,
    refresh: bool,
}

pub(in crate::parts) fn read(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    use ActionTargetType::*;
    let owner = one_of(
        o,
        "_abilityOwnerType",
        &[
            ("BUFF_OWNER", BuffOwner),
            ("BUFF_SOURCE", BuffSource),
            ("TARGET", Target),
        ],
        Data("require BUFF_OWNER, BUFF_SOURCE or TARGET"),
    )?;
    let overwrite = o.bool("_overwrite")?;
    let (minus, limited) = if overwrite {
        o.ignore(Unused::Native, &["_isMinus", "_isLimitValue"]);
        (false, false)
    } else {
        (o.bool("_isMinus")?, o.bool("_isLimitValue")?)
    };
    let limit = if limited {
        Some((optional_key(o, "_limitValueKey")?, o.float("_limitValue")?))
    } else {
        o.ignore(Unused::Native, &["_limitValueKey", "_limitValue"]);
        None
    };
    Ok(Box::new(Add {
        owner,
        name: optional_key(o, "_abilityName")?.unwrap_or_default(),
        key: optional_key(o, "_blackboardKeys")?.unwrap_or_default(),
        by: optional_key(o, "_addBlackboardKey")?,
        from_event: o.bool("_fromOwnerBlackBoard")?,
        overwrite,
        minus,
        limit,
        refresh: o.bool("_isUpdateSelector")?,
    }))
}

impl ActionNode for Add {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 32FBC14, 27BA408: no ability_name override, snapshot ability or buff ability fallback.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.name.is_empty() || self.key.is_empty() {
            return false;
        }
        let Some(a) = b
            .action_target(s, self.owner)
            .filter(|&id| b.any_unit(id).is_some())
            .and_then(|id| b.named_ability(id, &self.name))
        else {
            return false;
        };
        let dest = b.ability(&a).board.clone();
        let own = b.board(Some(&dest));
        let from = if self.from_event { b.board(board) } else { own };
        let by = self
            .by
            .as_ref()
            .and_then(|key| from.number(key))
            .unwrap_or(1.);
        let mut value = by;
        if !self.overwrite {
            let old = own.number(&self.key).unwrap_or_default();
            value = if self.minus { old - by } else { old + by };
            if let Some((key, default)) = &self.limit {
                let bound = key.as_ref().and_then(|k| own.number(k)).unwrap_or(*default);
                value = if self.minus {
                    value.max(bound)
                } else {
                    value.min(bound)
                };
            }
        }
        b.write(Some(&dest), &self.key, BlackboardValue::Number(value));
        if self.refresh {
            b.update_selector(&a);
        }
        true
    }
}
