//! Deck grants and exchanges of raw prices (3238744, 31D1640).
use super::optional_key;
use super::{Site, buff::new_buff, one_of, target};
use crate::engine::{
    BattleController as B, BlackboardValue as Value, CardRef, PlayerSide,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::{AbilityBuff, Attribute, BuffData, card::Grant};
use crate::parts::card::Selector;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

/// Card.ContainsDeckBuff 278FC60 → 2796C0C: deck grants, not ordinary card buffs.
pub(super) fn has(b: &B, c: CardRef, key: &str) -> bool {
    b.card(c).grants.iter().rev().any(|g| g.key == key)
}

/// CardUtil.CollectByDeckSelector 27840C0: iterates Deck.m_cards (b.hand) and keeps verified cards.
pub(super) fn collect_by_selector(b: &B, source: CardRef, selector: &Selector) -> Vec<CardRef> {
    b.hand(source.side)
        .filter(|&c| selector.verify(b, Some(source), c))
        .collect()
}

/// CardUtil.CollectBySelectOrder 2783C5C / _IsInOrderMask 2783AE4 / _IsInOrder 278431C.
pub(super) fn collect_by_order(
    b: &B,
    source: CardRef,
    selector: &Selector,
    order_mask: i32,
    count: i32,
) -> Vec<CardRef> {
    let candidates: Vec<_> = b
        .hand(source.side)
        .filter(|&c| {
            selector.verify(b, Some(source), c) || (c == source && b.shown_in_list(source))
        })
        .collect();
    let max_cnt = candidates.len() as i32;
    // 27843DC: IndexOf among the candidates.
    let at = candidates.iter().position(|&c| c == source);
    let at = at.map(|i| i as i32);
    candidates
        .into_iter()
        .enumerate()
        .filter(|&(i, _)| in_order_mask(max_cnt, count, order_mask, i as i32, at))
        .map(|(_, c)| c)
        .collect()
}

/// CardUtil._IsInOrderMask 2783AE4 / _IsInOrder 278431C. `at` is the index of the source card.
fn in_order_mask(max_cnt: i32, cnt: i32, mask: i32, index: i32, at: Option<i32>) -> bool {
    (1..=5).any(|order| {
        (mask & (1 << order)) != 0
            && match order {
                // FROM_LEFT 278440C
                1 => index < cnt,
                // MIDDLE 278446C
                2 => {
                    let start = (max_cnt - cnt).max(0) >> 1;
                    let end = (start + cnt).min(max_cnt);
                    index >= start && index < end
                }
                // FROM_RIGHT 2784434
                3 => index >= max_cnt - cnt,
                // NEXT_TO_RIGHT 2784448
                4 => at.is_some_and(|at| index > at && index <= at + cnt),
                // NEXT_TO_LEFT 2784418
                _ => at.is_some_and(|at| index < at && index >= at - cnt),
            }
    })
}

#[derive(Debug)]
struct Contains {
    who: Target,
    key: String,
    uid: Option<String>,
}
pub(in crate::parts) fn contains(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let uid = if v.bool("_useSpecifiedCardUid")? {
        Some(v.string("_cardUidBBKey")?.into())
    } else {
        v.ignore(Unused::Native, &["_cardUidBBKey"]);
        None
    };
    Ok(Box::new(Contains {
        who: target(v, "_target")?,
        key: v.string("_key")?.into(),
        uid,
    }))
}
impl ActionNode for Contains {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// CheckContainsDeckBuff 31CF2A4.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b
            .action_target(s, self.who)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let card = if let Some(key) = &self.uid {
            let bb = b.board(board);
            if !bb.has(key) {
                return false;
            }
            b.find_card(
                b.unit(id).player_side,
                bb.int(key).unwrap_or_default() as u32,
            )
        } else {
            b.card_of(id)
        };
        card.is_some_and(|c| has(b, c, &self.key))
    }
}

#[derive(Debug)]
pub(super) struct Gift {
    pub(super) data: Arc<BuffData>,
    next: bool,
    hand: bool,
    off_hand: bool,
    special: bool,
    switch: bool,
}
impl Gift {
    pub(super) fn read(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Self> {
        let mut d = v.get("_deckBuff")?.object()?;
        let next = one_of(
            &mut d,
            "lifeType",
            &[("ALL_THE_TIME", false), ("UNTIL_NEXT_SPAWN", true)],
            Data("require ALL_THE_TIME or UNTIL_NEXT_SPAWN"),
        )?;
        // Only Legion puts cards in hand (2DA4A88, 2DAAF10); not the card panel.
        let hand = d.bool("affectInHand")?;
        let special = d.bool("ignoreSpecialBuild")?;
        let switch = !d.bool("wontSpawnWhenRallyPointSwitch")?;
        d.ignore(
            Unused::Battle,
            &[
                "cardEffectType",
                "cardAnimWhenDeckbuffAdd",
                "showToastWhenAffect",
                "skinId",
            ],
        );
        let off_hand = d.bool("affectOutOfHand")?;
        let data = new_buff(v, d.get("buff")?.object()?, Target::Target, site)?;
        d.close();
        Ok(Self {
            data,
            next,
            hand,
            off_hand,
            special,
            switch,
        })
    }
    pub(super) fn give(&self, b: &mut B, c: CardRef, board: Option<&BoardRef>, key: String) {
        let given = AbilityBuff {
            data: self.data.clone(),
            board: Arc::new(b.board(board).clone()),
        };
        b.card_mut(c).grants.push(Grant {
            given,
            key,
            next: self.next,
            in_hand: self.hand,
            off_hand: self.off_hand,
            ignore_special: self.special,
            on_switch: self.switch,
        });
        b.refresh_card_snapshot(c);
    }
}
#[derive(Debug)]
struct Create {
    gift: Gift,
    who: Target,
    hand: bool,
    except_tokens: bool,
    only_tokens: bool,
    except: bool,
    only: bool,
    check: bool,
}
pub(in crate::parts) fn create(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if v.bool("_randomOneDeckCard")? {
        return Err(v.reject(
            "_randomOneDeckCard",
            crate::read::Rule::Cards("requires UnityEngine.Random (3238A74)"),
        ));
    }
    Ok(Box::new(Create {
        gift: Gift::read(v, site)?,
        who: target(v, "_target")?,
        hand: v.bool("_filterIsInHand")?,
        except_tokens: v.bool("_exceptTokenAndTrap")?,
        only_tokens: v.bool("_onlyTokenAndTrap")?,
        except: v.bool("_excludeTarget")?,
        only: v.bool("_onlyToTarget")?,
        check: v.bool("_checkContainsBeforeAdd")?,
    }))
}
impl ActionNode for Create {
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
        let uid = b
            .action_target(s, self.who)
            .filter(|&x| b.is_character(x))
            .map(|id| b.character_data(id).member.card);
        if uid.is_none() && (self.except || self.only) {
            return false;
        }
        let side = s
            .source
            .map_or(PlayerSide::Default, |id| b.unit(id).player_side);
        let key = &self.gift.data.key;
        let cards: Vec<_> = b
            .hand(side)
            .filter(|&c| {
                let data = b.card_data(c);
                let same = Some(data.member.card) == uid;
                let normal = data.profession & 0x27f != 0;
                (!self.hand || b.in_hand(c))
                    && (!self.except_tokens || normal)
                    && (!self.only_tokens || !normal)
                    && !has(b, c, key)
                    && (!self.except || !same)
                    && (!self.only || same)
            })
            .collect();
        for c in cards {
            if !self.check || !has(b, c, key) {
                self.gift.give(b, c, board, key.to_string());
            }
        }
        true
    }
}

/// CreateDeckBuffWithDeckSelector 3239128 / CardUtil.CollectByDeckSelector 27840C0.
#[derive(Debug)]
struct CreateBySelector {
    gift: Gift,
    who: Target,
    selector: Selector,
}
pub(in crate::parts) fn create_by_selector(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(CreateBySelector {
        gift: Gift::read(v, site)?,
        who: target(v, "_actionSource")?,
        selector: Selector::read(v, "_deckSelector")?,
    }))
}
impl ActionNode for CreateBySelector {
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
        let Some(card) = b.operator(s, self.who).and_then(|id| b.card_of(id)) else {
            return false;
        };
        let key = &self.gift.data.key;
        for c in collect_by_selector(b, card, &self.selector) {
            self.gift.give(b, c, board, key.clone());
        }
        true
    }
}

/// CreateDeckBuffWithSelectOrder 3239838 (allowedSource 32397D0).
#[derive(Debug)]
struct CreateBySelectOrder {
    gift: Gift,
    who: Target,
    selector: Selector,
    order: i32,
    use_token: bool,
}
pub(in crate::parts) fn create_by_select_order(
    v: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(CreateBySelectOrder {
        gift: Gift::read(v, site)?,
        who: target(v, "_actionSource")?,
        selector: Selector::read(v, "_deckSelector")?,
        order: v.mask("_selectOrder", super::card_buff::ORDERS)?,
        use_token: v.bool("_useTokenAsSouurceCard")?,
    }))
}
impl ActionNode for CreateBySelectOrder {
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
        let source = b.operator(s, self.who);
        let Some(card) = source.and_then(|id| b.related_card(id, self.use_token)) else {
            return false;
        };
        let count = b.board(board).int("cnt").unwrap_or(0);
        let found = collect_by_order(b, card, &self.selector, self.order, count);
        for &c in &found {
            self.gift.give(b, c, board, self.gift.data.key.clone());
        }
        !found.is_empty()
    }
}

/// SortDeck 3239EDC: BattleController.SortDeckRuntime 26E34F8 of the side of the character.
#[derive(Debug)]
struct Sort(Target);
pub(in crate::parts) fn sort(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Sort(target(v, "_source")?)))
}
impl ActionNode for Sort {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, self.0) else {
            return false;
        };
        b.prices_changed(b.unit(id).player_side, &[], false);
        true
    }
}

#[derive(Debug)]
struct ResetRespawn(String, bool, bool);
pub(in crate::parts) fn reset_respawn(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(ResetRespawn(
        v.string("_blackBoardKey")?.into(),
        v.bool("_forceRespawningState")?,
        v.bool("_waitFirstPeriod")?,
    )))
}
impl ActionNode for ResetRespawn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let uid = b
            .board(board)
            .text(&self.0)
            .filter(|_| !self.0.is_empty())
            .and_then(|v| v.trim().parse().ok());
        let Some(c) = uid.and_then(|uid| b.find_card(PlayerSide::Default, uid)) else {
            return false;
        };
        if self.1 {
            b.transition(c, crate::entity::card::CardState::Respawning);
        }
        b.card_mut(c).reset_respawn(self.2);
        true
    }
}
#[derive(Debug)]
struct Finish(Target, String, bool);
pub(in crate::parts) fn finish(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Finish(
        target(v, "_target")?,
        v.string("_deckBuffKey")?.into(),
        v.bool("_removeFromAllCard")?,
    )))
}
impl ActionNode for Finish {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.1.is_empty() {
            return false;
        }
        if self.2 {
            for c in b.hand(PlayerSide::Default).collect::<Vec<_>>() {
                b.finish_grants(c, &self.1);
            }
        } else {
            let Some(id) = b.action_target(s, self.0).filter(|&id| b.is_character(id)) else {
                return false;
            };
            let uid = b.character_data(id).member.card;
            for side in b.active_sides() {
                if let Some(c) = b.find_card(side, uid) {
                    b.finish_grants(c, &self.1);
                }
            }
        }
        true
    }
}
#[derive(Debug)]
struct Swap {
    who: Target,
    all: Selector,
    right: Selector,
    count: String,
    min: String,
    gift: Gift,
    emit: bool,
}
pub(in crate::parts) fn swap(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Swap {
        who: target(v, "_sourceType")?,
        all: Selector::read(v, "_selector")?,
        right: Selector::read(v, "_rightSelector")?,
        count: v.string("_countKey")?.into(),
        min: v.string("_minCostReduceKey")?.into(),
        emit: v.bool("_emitPredefinedLocationReached")?,
        gift: Gift::read(v, site)?,
    }))
}
#[test]
fn preferred_right_card_can_pair_twice() {
    use crate::engine::{
        Blackboard, Buff,
        action::{ActionList, BUFF},
        edited_neighbours,
    };
    let (mut b, id, _) = edited_neighbours(|r| {
        let mut third = r.squad[0].clone();
        third.member.card = 3;
        r.squad.push(third);
    });
    let cards: Vec<_> = b.hand(b.unit(id).player_side).collect();
    let a = b.unit(id).parts[0].clone();
    let mut extra = Blackboard::default();
    extra.put("pairs", Value::Number(2.));
    b.merge_ability_board(&a, &extra);
    let board = b.ability(&a).board.clone();
    let data = Arc::new(BuffData::from(Buff {
        key: "swap".into(),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    }));
    let node = Swap {
        who: Target::Target,
        all: Selector::default(),
        right: Selector::default(),
        count: "pairs".into(),
        min: "minimum".into(),
        gift: Gift {
            data,
            hand: false,
            off_hand: false,
            next: false,
            special: false,
            switch: false,
        },
        emit: false,
    };
    let list = ActionList::new(vec![Box::new(node)]);
    let mut snapshot = b.snapshot();
    snapshot.target = Some(id);
    assert!(
        list.node(0)
            .execute(&mut b, Some(&board), BUFF, &mut snapshot)
    );
    let count = |i: usize| {
        b.card(cards[i])
            .grants
            .iter()
            .filter(|g| g.key.starts_with("swap#"))
            .count()
    };
    assert_eq!([count(0), count(1), count(2)], [1, 1, 2]);
}

impl ActionNode for Swap {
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
        let Some(id) = b
            .action_target(s, self.who)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let count = b.board(board).int(&self.count).unwrap_or(1);
        if count <= 0 {
            return false;
        }
        let min = b.board(board).int(&self.min).unwrap_or(-1);
        let side = b.unit(id).player_side;
        let key = format!("{}#{}", self.gift.data.key, b.character(id).card_uid);
        let cards: Vec<_> = b
            .hand(side)
            .filter(|&c| self.all.verify(b, None, c))
            .collect();
        let mut prices = Vec::new();
        let mut used = vec![false; cards.len()];
        // 31D1E74: first prefer rightSelector, then fill missing pairs from all remaining cards.
        for prefer in [true, false] {
            let mut right = cards.len();
            for left in 0..cards.len().min(count as usize) {
                if used[left] {
                    continue;
                }
                while right > left + 1
                    && (if prefer {
                        !self.right.verify(b, None, cards[right - 1])
                    } else {
                        used[right - 1]
                    })
                {
                    right -= 1;
                }
                if right <= left + 1 {
                    break;
                }
                // 31D1F98 advances only the left index. The first pass can reuse a right card.
                for (i, j) in [(left, right - 1), (right - 1, left)] {
                    used[i] = true;
                    prices.push((
                        b.card_data(cards[i]).member.card,
                        b.card(cards[j]).snapshot.int(Attribute::Cost),
                    ));
                }
            }
        }
        if !b.override_prices(side, key.clone(), &prices, min) {
            return false;
        }
        for &(uid, _) in &prices {
            let c = b.find_card(side, uid).unwrap();
            self.gift.give(b, c, board, key.clone());
        }
        b.prices_changed(side, &prices, self.emit);
        true
    }
}
#[derive(Debug)]
struct Remove(Target);
pub(in crate::parts) fn remove(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Remove(target(v, "_sourceType")?)))
}
impl ActionNode for Remove {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(c) = b.action_target(s, self.0).and_then(|id| b.card_of(id)) else {
            return false;
        };
        b.remove_price(c);
        true
    }
}
/// AssignCardRemainingCntToBlackboard.
#[derive(Debug)]
struct Remaining {
    card: String,
    key: String,
}
pub(in crate::parts) fn remaining(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Remaining {
        card: optional_key(v, "_cardKey")?.unwrap_or_default(),
        key: optional_key(v, "_blackboardKey")?.unwrap_or_default(),
    }))
}
impl ActionNode for Remaining {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 3198FC0: every card of this id in the hand of the default deck counts.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        if self.card.is_empty() || self.key.is_empty() {
            return false;
        }
        let count: i32 = b
            .hand(crate::engine::PlayerSide::Default)
            .filter(|&c| b.card_data(c).member.character == self.card && b.in_hand(c))
            .map(|c| b.card(c).stock)
            .sum();
        b.write(board, &self.key, Value::Number(count as f32));
        true
    }
}
#[derive(Debug)]
struct Assign(Target, String, bool, bool, bool);
pub(in crate::parts) fn assign(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Assign(
        target(v, "_targetType")?,
        v.string("_blackBoardKey")?.into(),
        v.bool("_assignAsString")?,
        v.bool("_assignHostOrToken")?,
        v.bool("_assignAsKey")?,
    )))
}
impl ActionNode for Assign {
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
        let Some(id) = b.action_target(s, self.0).filter(|&id| b.is_character(id)) else {
            return false;
        };
        if self.1.is_empty() {
            return false;
        }
        let uid = if self.3 {
            b.character_data(id).linked
        } else {
            b.character(id).card_uid
        };
        if self.2 && self.4 {
            b.write(board, &uid.to_string(), Value::Number(1.));
        } else {
            b.write(
                board,
                &self.1,
                if self.2 {
                    Value::String(uid.to_string())
                } else {
                    Value::Number(uid as f32)
                },
            );
        }
        true
    }
}
