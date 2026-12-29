//! TriggerSpecifiedAbility 332B6CC, of which only the part for a StealAttributeAbility is there.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::{
    BattleController,
    context::{ActionTargetType, Snapshot},
};
use crate::parts::ability::steal::lose;
use crate::read::{Object, Result, Rule::Abilities};

#[derive(Debug)]
struct GiveBack {
    owner: ActionTargetType,
    target: ActionTargetType,
    name: Option<String>,
    asks: bool,
}
pub(in crate::parts) fn give_back(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    for (field, wanted) in [
        ("_triggerStealAttrAbility", true),
        ("_triggerEnergyBuffAbility", false),
        ("_triggerProjectileToTileOnceAbilityBySubSelector", false),
    ] {
        let field = o.get(field)?;
        let rule = "require only the steal of an attribute";
        field.require(field.bool()? == wanted, Abilities(rule))?;
    }
    Ok(Box::new(GiveBack {
        owner: target(o, "_ownerType")?,
        target: target(o, "_targetType")?,
        name: super::optional_key(o, "_abilityName")?,
        asks: o.bool("_checkCanUseAblityFlag")?,
    }))
}
impl ActionNode for GiveBack {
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
        let owner = b.action_target(s, self.owner);
        let owner = owner.filter(|&id| b.any_unit(id).is_some());
        let Some(owner) = owner.filter(|&id| !self.asks || b.unit(id).can_attack()) else {
            return false;
        };
        let written = b.board(board).text("ability_name");
        let name = written.or(self.name.as_deref());
        let named = name.and_then(|name| b.named_ability(owner, name));
        let Some(ability) = named else {
            return false;
        };
        let target = b.action_target(s, self.target);
        lose(b, &ability, target, s.buff);
        true
    }
}
