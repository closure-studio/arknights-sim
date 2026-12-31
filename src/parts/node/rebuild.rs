//! RebuildCharacterOnRandomTile (33420A8).
use super::{Site, buff::new_buff, target};
use crate::engine::{
    BattleController, ObjectPtr, Spawn, SpawnResult,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::card::{CardBuff, Lifetime};
use crate::entity::{AbilityBuff, AbilityPtr, BuffData};
use crate::read::{Object, Result, Unused};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
struct Rebuild {
    target: Target,
    buff: Option<Arc<BuffData>>,
}
pub(in crate::parts) fn read(
    v: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(v, "_target")?;
    let buff = if v.bool("_createBuff")? {
        let data = v.get("_buff")?.object()?;
        Some(new_buff(v, data, None, site)?)
    } else {
        v.ignore(Unused::Native, &["_buff"]);
        None
    };
    Ok(Box::new(Rebuild { target, buff }))
}
impl ActionNode for Rebuild {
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
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        let Some(c) = b.card_of(id) else {
            return false;
        };
        b.character_mut(id).allow_refund = false;
        // 26EA7FC, a ratio with the card as its own source.
        let own = &b.card_data(c).member;
        let (key, uid) = (own.character.clone(), own.card);
        let given = b.board(board).clone();
        b.add_card_buff(
            c,
            CardBuff {
                checker: None,
                stack_key: key.clone(),
                key,
                life: Lifetime::Next,
                board: given,
                owner: ObjectPtr::NULL,
                uid: Some(uid),
                advance: 0,
                source: None,
                ratio: true,
            },
        );
        b.withdraw(id, false, true, false);
        if b.alive(id) {
            return false;
        }
        let direction = b.random_imp().next_max(4) as u8;
        // 3342AC8 over FindTilesInGlobalRange 2AADAF8: column by column from the left, each from the bottom.
        let free = Spawn {
            free: true,
            ..Spawn::default()
        };
        let map = &b.stage().map;
        let (width, height) = (map.width as i32, map.height as i32);
        let tiles: Vec<_> = (0..width)
            .flat_map(|col| (0..height).map(move |row| GridPosition { row, col }))
            .filter(|&at| b.can_deploy(c, at, free) && b.accepts_build(at, b.card_data(c), false))
            .collect();
        if tiles.is_empty() {
            return false;
        }
        let at = tiles[b.random_imp().next_max(tiles.len() as i32) as usize];
        let SpawnResult::Succeeded(Some(rebuilt)) = b.spawn_card(c, at, direction, free) else {
            return false;
        };
        if let Some(data) = &self.buff {
            let given = AbilityBuff {
                data: data.clone(),
                board: Arc::new(b.board(board).clone()),
            };
            let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
            b.new_buff(rebuilt, s.source, &given, ability.as_ref());
        }
        true
    }
}
