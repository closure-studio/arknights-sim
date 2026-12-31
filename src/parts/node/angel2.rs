//! The nodes with which a shot of char_1041_angel2 brings an operator back from the hand.
use super::{Site, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, CardRef, Fp, Spawn, SpawnResult,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::{BuffData, card::CardState};
use crate::math::Vec2;
use crate::read::{Object, Result, Rule::Scope, Unused};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

/// CharacterSharedData.extraDatas while the tile selector of [`Deploy`] runs (333BFB8 to 333C03C).
#[derive(Clone, Copy)]
pub(in crate::parts) struct DeployPoint(pub Vec2);

/// Bit 1 of BuildableType.
const MELEE: i32 = 1;

#[derive(Debug)]
struct FindRespawning {
    who: Target,
    /// `_excludeCardBuffKey`
    exclude: String,
    /// `_keyToStore`
    store: Option<String>,
}
pub(in crate::parts) fn find(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if !o.bool("_onlyRecordDoNotRefreshRespawnTime")? {
        return Err(o.reject(
            "_onlyRecordDoNotRefreshRespawnTime",
            Scope("require a card that is only recorded"),
        ));
    }
    Ok(Box::new(FindRespawning {
        who: target(o, "_actionTarget")?,
        exclude: o.string("_excludeCardBuffKey")?.into(),
        store: optional_key(o, "_keyToStore")?,
    }))
}
impl FindRespawning {
    /// 3355BEC to 3355C98. How long it still takes, for a card that counts.
    fn waits(&self, b: &Battle, c: CardRef) -> Option<Fp> {
        let card = b.card(c);
        let counts = !b.card_data(c).is_token()
            && b.in_hand(c)
            && card.state == CardState::Respawning
            && card.condition.buildable & MELEE != 0
            && card.buffs.iter().all(|buff| buff.key != self.exclude);
        // 278C74C: without a time there is no respawn that could end.
        card.remaining.filter(|_| counts)
    }
}
impl ActionNode for FindRespawning {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 3355978: the longest respawn, then the highest cost, then the first in the deck.
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let who = b.action_target(s, self.who);
        let Some(id) = who.filter(|&id| b.is_character(id)) else {
            return false;
        };
        let mut best: Option<((Fp, i32), CardRef)> = None;
        for c in b.hand(b.unit(id).player_side) {
            let Some(time) = self.waits(b, c) else {
                continue;
            };
            let rank = (time, b.card_cost(c));
            if best.is_none_or(|(most, _)| rank > most) {
                best = Some((rank, c));
            }
        }
        // 3355EA0: the key stays as it was.
        let Some((_, c)) = best else { return false };
        if let Some(key) = &self.store {
            let uid = b.card_data(c).member.card.to_string();
            b.write(board, key, Value::String(uid));
        }
        true
    }
}

#[derive(Debug)]
struct Deploy {
    source: Target,
    card: String,
    direction: String,
    /// `_meleeSelectorAbilityName`
    selector: String,
    buffs: Vec<Arc<BuffData>>,
}
pub(in crate::parts) fn deploy(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    // 333BC8C asks neither for the target nor for the other two selectors.
    o.ignore(
        Unused::Native,
        &[
            "_targetType",
            "_rangedSelectorAbilityName",
            "_allSelectorAbilityName",
        ],
    );
    let mut buffs = Vec::new();
    let rows = o.get("_buffToCharacter")?;
    if !rows.value.is_null() {
        for row in rows.items()? {
            buffs.push(super::buff::new_buff(o, row.object()?, None, site)?);
        }
    }
    Ok(Box::new(Deploy {
        source: target(o, "_abilitySourceType")?,
        card: o.string("_cardIdKey")?.into(),
        direction: o.string("_directionKey")?.into(),
        selector: o.string("_meleeSelectorAbilityName")?.into(),
        buffs,
    }))
}
impl ActionNode for Deploy {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 333BC8C
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let who = b.action_target(s, self.source);
        let Some(id) = who.filter(|&id| b.is_character(id)) else {
            return false;
        };
        // 333BE70 to 333BEA8
        let uid = b.board(board).text(&self.card);
        let Some(uid) = uid.and_then(|text| text.trim().parse().ok()) else {
            return false;
        };
        let Some(c) = b.find_card(b.unit(id).player_side, uid) else {
            return false;
        };
        // 333BEC0: only for a melee card there is a selector.
        let selector = (b.card(c).condition.buildable & MELEE != 0)
            .then(|| b.named_ability(id, &self.selector))
            .flatten()
            .and_then(|a| b.ability_selector(&a));
        let point = s.projectile.and_then(|shot| b.shot(shot).trace_at);
        let (Some(selector), Some(point)) = (selector, point) else {
            return false;
        };
        let handle = b.extra_data.insert(Box::new(DeployPoint(point)));
        let card = b.card_of(id).expect("a character has a card");
        b.card_shared(card).extra = Some(handle);
        // 333BFD4 to 333C024: around the point of the shot, not around the owner.
        let tiles = b.find_tiles_at(&selector, point);
        b.card_shared(card).extra = None;
        let Some(&at) = tiles.first() else {
            // 333C11C
            if let Some(board) = board {
                b.remove_board_key(board, &self.card);
            }
            return false;
        };
        // 333C150
        let direction = b.board(board).int(&self.direction);
        let direction = direction.map_or(b.unit(id).direction, |way| {
            u8::try_from(way).unwrap_or(u8::MAX)
        });
        let how = Spawn {
            strict: true,
            free: true,
            ignore_advanced: true,
            ..Spawn::default()
        };
        // 333C0B8: a deployment that fails is a success of the node too.
        if let SpawnResult::Succeeded(Some(new)) = b.spawn_card(c, at, direction, how) {
            for data in &self.buffs {
                let copy = data.join(b.board(board));
                b.create_buff((new, Some(id)), data, copy, None, None);
            }
        }
        true
    }
}
