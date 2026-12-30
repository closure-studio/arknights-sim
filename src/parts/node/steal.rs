//! TriggerSpecifiedAbility 332B6CC: a successful lookup, not the result of a cast.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::{
    BattleController,
    context::{ActionTargetType, Snapshot},
};
use crate::parts::ability::steal::lose;
use crate::read::{Object, Result, Rule::Abilities};

#[derive(Debug)]
struct Trigger {
    steal: bool,
    energy: bool,
    owner: ActionTargetType,
    target: ActionTargetType,
    name: Option<String>,
    asks: bool,
}
pub(in crate::parts) fn give_back(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let projectile = o.get("_triggerProjectileToTileOnceAbilityBySubSelector")?;
    projectile.require(
        !projectile.bool()?,
        Abilities("require no projectile subselector"),
    )?;
    Ok(Box::new(Trigger {
        steal: o.bool("_triggerStealAttrAbility")?,
        energy: o.bool("_triggerEnergyBuffAbility")?,
        owner: target(o, "_ownerType")?,
        target: target(o, "_targetType")?,
        name: super::optional_key(o, "_abilityName")?,
        asks: o.bool("_checkCanUseAblityFlag")?,
    }))
}
impl ActionNode for Trigger {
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
        let named = name
            .filter(|name| !name.is_empty())
            .and_then(|name| b.named_ability(owner, name));
        let Some(ability) = named else {
            return false;
        };
        let target = b.action_target(s, self.target);
        if self.steal {
            lose(b, &ability, target, s.buff);
        }
        if self.energy {
            // 332BA18
            crate::parts::ability::energy::update(b, &ability);
        }
        true
    }
}
