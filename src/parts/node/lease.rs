use super::{Site, optional_key, target};
use crate::engine::BattleController as B;
use crate::engine::Fp;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::parts::ability::listener::lease;
use crate::read::{Object, Result};

/// RefreshTimedTileLease 32C6C60
#[derive(Debug)]
struct Refresh {
    owner: Target,
    tile: Target,
    ability: String,
    duration: Option<String>,
}
pub(in crate::parts) fn refresh(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Refresh {
        owner: target(o, "_abilityOwnerType")?,
        tile: target(o, "_tileOwnerType")?,
        ability: optional_key(o, "_abilityName")?.unwrap_or_default(),
        duration: optional_key(o, "_durationKey")?,
    }))
}
impl ActionNode for Refresh {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let owner = b.action_target(s, self.owner);
        let tile = b.action_target(s, self.tile);
        let (Some(owner), Some(g)) = (owner, tile.and_then(|id| b.root_tile(id))) else {
            return false;
        };
        if self.ability.is_empty() {
            return false;
        }
        let Some(a) = lease::named(b, owner, &self.ability) else {
            return false;
        };
        let duration = match &self.duration {
            None => None,
            Some(key) => match b.board(board).number(key) {
                None => return false,
                own => own.map(Fp::from_float),
            },
        };
        lease::refresh(b, &a, g, duration)
    }
}
