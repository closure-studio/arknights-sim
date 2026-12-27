//! Selectors whose second input is a card or another character's current mode.
use super::{Advanced, Preferring, read_preference};
use crate::engine::{
    BattleController as B, Blackboard, Given, InstanceId as Id, Selector, SelectorClass,
    SelectorRef,
};
use crate::math::Vec2;
use crate::read::{Fields, Result, Unused};
use std::sync::Arc;

type Class = Result<Arc<dyn SelectorClass>>;
#[derive(Debug)]
enum Family {
    Host,
    Tokens,
}
pub(in crate::parts) fn host(_: &mut dyn Fields) -> Class {
    Ok(Arc::new(Family::Host))
}
pub(in crate::parts) fn tokens(_: &mut dyn Fields) -> Class {
    Ok(Arc::new(Family::Tokens))
}
impl SelectorClass for Family {
    fn read_board(&self, board: &Blackboard) -> Given {
        super::group_given(&None, board)
    }
    fn find_targets(&self, b: &mut B, s: &SelectorRef, _: Vec2) -> Option<Vec<Id>> {
        let owner = b.selector(s).owner.lock(b)?;
        Some(match self {
            Self::Host => b.hosts_of(owner),
            Self::Tokens => b.enemies_of(owner),
        })
    }
    // 2AFF8C8/2B00A00 check a valid enemy, not whether the candidate is alive.
    fn contains_target(&self, b: &B, s: &Selector, target: Id) -> bool {
        let Some(owner) = s.owner.lock(b) else {
            return false;
        };
        if !b.is_enemy(target) || b.instance_uid(target) == 0 {
            return false;
        }
        match self {
            Self::Host => b.is_enemy(owner) && b.enemy(owner).host_uid == b.instance_uid(target),
            Self::Tokens => b.enemy(target).host_uid == b.instance_uid(owner),
        }
    }
}
#[derive(Debug)]
struct Linked(Advanced, Query);
#[derive(Debug)]
enum Query {
    Transport { side: Option<i32>, card: bool },
    Blocked { prefer: bool, limit: Option<usize> },
    Allies { tokens: bool },
    Merge { include: bool },
}
pub(in crate::parts) fn transport(f: &mut dyn Fields) -> Class {
    let side = f.whole("_validPlayerSide")?;
    Ok(Arc::new(Linked(
        Advanced::read(f)?,
        Query::Transport {
            side: (!f.truth("_checkPlayerSideSameWithOwner")?).then_some(side),
            card: f.truth("_onlySelectTargetWithValidCardUid")?,
        },
    )))
}
pub(in crate::parts) fn blocked(f: &mut dyn Fields) -> Class {
    let limit = f.whole("_shrinkNum")?.max(0) as usize;
    Ok(Arc::new(Linked(
        Advanced::read(f)?,
        Query::Blocked {
            prefer: f.truth("_pickMyTokenFirst")?,
            limit: f.truth("_shrinkInTheEnd")?.then_some(limit),
        },
    )))
}
pub(in crate::parts) fn allies(f: &mut dyn Fields) -> Class {
    Ok(Arc::new(Linked(
        Advanced::read(f)?,
        Query::Allies {
            tokens: f.truth("_onlyForToken")?,
        },
    )))
}
pub(in crate::parts) fn merge(f: &mut dyn Fields) -> Class {
    Ok(Arc::new(Linked(
        Advanced::read(f)?,
        Query::Merge {
            include: f.truth("_includeOwner")?,
        },
    )))
}
fn append(found: &mut Vec<Id>, ids: impl IntoIterator<Item = Id>) {
    for id in ids {
        if !found.contains(&id) {
            found.push(id);
        }
    }
}
impl SelectorClass for Linked {
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.0.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.0.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.0.takes_camouflaged
    }
    fn post_filter(&self, b: &mut B, s: &SelectorRef, found: &mut Vec<Id>) {
        let Some(owner) = b.selector(s).owner.lock(b) else {
            found.clear();
            return;
        };
        // 2B0E634: even when selecting the opposite side the deck queried belongs to the owner.
        if let Query::Transport { side, card } = self.1 {
            let own = b.unit(owner).player_side;
            found.retain(|&id| {
                b.unit(id).player_side as i32 == side.unwrap_or(own as i32)
                    && (!card
                        || b.is_character(id)
                            && b.find_card(own, b.character(id).card_uid).is_some())
            });
        }
        self.0.post_filter(b, s, found);
        // 2AFA24C: the first limit precedes the blocked check; do not refill it.
        if let Query::Blocked { prefer, limit } = self.1 {
            found.retain(|&id| b.is_enemy(id) && b.blocker(id).is_some());
            if prefer && b.is_character(owner) {
                let uid = b.character(owner).card_uid;
                found.sort_by_key(|&id| {
                    !b.blocker(id)
                        .is_some_and(|x| b.is_character(x) && b.character_data(x).linked == uid)
                });
            }
            if let Some(n) = limit {
                found.truncate(n);
            }
        }
    }
    fn find_targets(&self, b: &mut B, s: &SelectorRef, at: Vec2) -> Option<Vec<Id>> {
        let own = b.selector(s);
        let owner = own.owner.lock(b)?;
        let mut found = Vec::new();
        // 2B41784: linked entries precede the ordinary search, not its sorted result.
        if let Query::Merge { include } = self.1 {
            if b.is_character(owner) {
                let range = own.range.as_ref()?;
                found.extend(
                    b.token_or_host(owner)
                        .filter(|&id| b.range_holds(range, b.ability_position(id)))
                        .take(own.given.most),
                );
                if include {
                    found.push(owner);
                }
            }
        }
        let ordinary = b.search_range(s, at)?;
        if !matches!(self.1, Query::Merge { .. }) {
            found = ordinary;
        } else {
            append(&mut found, ordinary);
        }
        if let Query::Allies { tokens: true } = self.1 {
            found.retain(|&id| {
                b.is_character(owner)
                    && b.is_character(id)
                    && b.character_data(id).linked == b.character(owner).card_uid
            });
        }
        self.post_filter(b, s, &mut found);
        if matches!(self.1, Query::Allies { .. }) {
            // 2AC2A2C ranks allies once; the output is their ordered, unique blocked enemies.
            let mut enemies = Vec::new();
            if b.alive(owner) && b.is_character(owner) {
                for ally in found.into_iter().filter(|&id| b.is_character(id)) {
                    append(
                        &mut enemies,
                        b.blocked_by(ally)
                            .into_iter()
                            .filter(|&id| !b.unit(id).invincible()),
                    );
                }
            }
            return Some(enemies);
        }
        Some(found)
    }
}

#[derive(Debug)]
struct Borrowed {
    base: Preferring,
    host: bool,
    blocked: bool,
    plain: bool,
    display: bool,
    only: bool,
    own_tile: bool,
}
pub(in crate::parts) fn borrowed(f: &mut dyn Fields) -> Class {
    let base = read_preference(f)?;
    // Pairs are only read by secondary filter 4, rejected by read_preference.
    f.ignore(Unused::Native, &["_buffKeyPairs"]);
    let own_tile = f.truth("_alwaysIncludeMyTile")?;
    if !own_tile {
        f.ignore(Unused::Native, &["_myTileRange"]);
    }
    Ok(Arc::new(Borrowed {
        base,
        host: f.truth("_fetchHost")?,
        blocked: f.truth("_onlyBlockedTargets")?,
        plain: f.truth("_withoutSecondaryFilter")?,
        display: f.truth("_showRangeInDisplay")?,
        only: f.truth("_onlyHostOrTokenRangeEffectIfExist")?,
        own_tile,
    }))
}
impl Borrowed {
    fn live(&self, b: &B, id: Id) -> Vec<Id> {
        if !b.is_character(id) {
            return Vec::new();
        }
        if self.host {
            b.fetch_host(id)
                .filter(|&x| b.alive(x))
                .into_iter()
                .collect()
        } else {
            b.tokens(id).filter(|&x| b.alive(x)).collect()
        }
    }
    fn attack(b: &B, id: Id) -> Option<SelectorRef> {
        let u = b.unit(id);
        b.ability_selector(u.modes.get(u.mode)?.attack.as_ref()?)
    }
}
impl SelectorClass for Borrowed {
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.read_board(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range()
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged()
    }
    fn contains(&self, b: &B, s: &Selector, point: Vec2, origin: bool) -> bool {
        let linked = s
            .owner
            .lock(b)
            .filter(|_| self.display && !origin)
            .map(|id| self.live(b, id))
            .unwrap_or_default();
        ((!self.only || linked.is_empty())
            && s.range
                .as_ref()
                .is_some_and(|r| b.point_in_range(r, point, origin)))
            || (self.own_tile
                && !linked.is_empty()
                && s.my_tile.as_ref().is_some_and(|r| b.range_holds(r, point)))
            || linked
                .into_iter()
                .filter_map(|id| Self::attack(b, id))
                .any(|a| {
                    b.selector(&a)
                        .range
                        .as_ref()
                        .is_some_and(|r| b.range_holds(r, point))
                })
    }
    // 2ABBCFC/2ABC56C: borrow attack geometry, never the other ability's validator or limit.
    fn find_targets(&self, b: &mut B, s: &SelectorRef, at: Vec2) -> Option<Vec<Id>> {
        let owner = b.selector(s).owner.lock(b)?;
        let ids = self.live(b, owner);
        let mut found = if self.only && !ids.is_empty() {
            Vec::new()
        } else {
            b.search_range(s, at)?
        };
        let options = b.selector(s).options.clone()?;
        let include_own = self.own_tile && !ids.is_empty();
        for id in ids {
            if self.blocked {
                let blocked = b.blocked_by(id);
                append(
                    &mut found,
                    blocked
                        .into_iter()
                        .filter(|&x| b.validates(s, x) && options.verify(b, x)),
                );
            } else if let Some(a) = Self::attack(b, id) {
                if let Some(extra) = b.search_with_range(s, &a, b.ability_position(id)) {
                    append(&mut found, extra);
                }
            }
        }
        // _AppendMyTileTargets 2ABCB80 follows the linked search and starts with blocked enemies.
        if include_own {
            let blocked = b.blocked_by(owner);
            append(
                &mut found,
                blocked
                    .into_iter()
                    .filter(|&id| b.validates(s, id) && options.verify(b, id)),
            );
            if let Some(extra) = b
                .selector(s)
                .my_tile
                .clone()
                .and_then(|range| b.search_geometry(s, &range, b.ability_position(owner)))
            {
                append(&mut found, extra);
            }
        }
        self.post_filter(b, s, &mut found);
        Some(found)
    }
    fn post_filter(&self, b: &mut B, s: &SelectorRef, found: &mut Vec<Id>) {
        if self.plain {
            self.base.base.post_filter(b, s, found);
        } else {
            self.base.post_filter(b, s, found);
        }
    }
}
