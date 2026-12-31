//! ResetBornState 334400C: another clip for the rest of the deployment.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Fp};
use crate::entity::Character;
use crate::read::{Object, Result, Rule::Data};

#[derive(Debug)]
struct ResetBorn(ActionTargetType, String);
pub(in crate::parts) fn read(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = o.get("_animKey")?;
    let name = key.string()?;
    // 2B5E9AC forces the clip, which only the one that plays already would notice.
    if name.is_empty() || name == "Born" {
        return Err(key.reject(Data("require a clip other than Born")));
    }
    let effect = o.get("_effect")?;
    let none = effect.nullable_string()?.is_none_or(str::is_empty);
    effect.require(none, Data("require no effect of its own"))?;
    let who = target(o, "_target")?;
    if !site.owns(who) {
        return Err(o.reject(
            "_target",
            Data("require the loaded unit, whose clips are known"),
        ));
    }
    let plan = site.t.animation.as_mut();
    plan.ok_or_else(|| o.reject("_animKey", Data("require unit animation preflight")))?
        .plays(name);
    Ok(Box::new(ResetBorn(who, name.into())))
}
impl ActionNode for ResetBorn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 2B5E888. The effect of the deployment, which it ends, only shows.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, self.0) else {
            return false;
        };
        if b.character(id).state() != Character::BORN {
            return false;
        }
        let real = b.character_data(id).deployment.real_born;
        let Some(seconds) = b.play_state_clip(id, &self.1, !real) else {
            return false;
        };
        b.character_mut(id).born_override = Fp::from_float(seconds);
        true
    }
}
