//! A card buff outlives the dummy or unit that gave it. Only held and synced buffs require a live BuffId.
use super::{Site, deck::Gift, one_of, optional_key, target};
use crate::engine::{
    BattleController as Battle, Blackboard, Fp, ObjectPtr, PlayerSide,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::card::{CardBuff, CardState, Lifetime};
use crate::parts::card::Selector;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kin {
    Token,
    Host,
}
/// CardUtil.SelectOrderMask.
pub(super) const ORDERS: &[(&str, i32)] = &[
    ("NONE", 0),
    ("FROM_LEFT", 2),
    ("MIDDLE", 4),
    ("FROM_RIGHT", 8),
    ("FROM_LEFT_OR_RIGHT", 10),
    ("NEXT_TO_RIGHT", 16),
    ("NEXT_TO_LEFT", 32),
    ("NEXT_TO", 48),
];
#[derive(Debug)]
enum Filter {
    All {
        except_owner: bool,
        operators: bool,
        buff: bool,
    },
    Profession(Option<i32>, i32),
    Tag(String),
    Deck(String),
    Selector(Selector, Target),
    SequenceOrder {
        selector: Selector,
        order: i32,
        count: i32,
        use_token: bool,
    },
    SelectOrder {
        selector: Selector,
        order: i32,
        count: i32,
        use_token: bool,
        who: Target,
    },
    List {
        selectors: Vec<(Selector, i32)>,
        use_token: bool,
        who: Target,
        deck: Option<Gift>,
        cards: bool,
    },
    /// Whoever has the ability of this name, with the id or the unique id of the cards as keys of its board.
    Marked {
        who: Target,
        ability: Option<String>,
        unique: bool,
    },
}
#[derive(Debug)]
struct Add {
    target: Target,
    /// The card is that of its host, for a token, or else that of its token.
    linked: Option<Kin>,
    filter: Option<Filter>,
    inherit: bool,
    ratio: bool,
    hand: bool,
    key: Option<String>,
    limit: bool,
    life: i32,
}
/// A buff from a card has no source buff, so it cannot live as long as one.
fn life(v: &mut Object<'_>, by_card: bool) -> Result<i32> {
    let life = one_of(
        v,
        "_lifeType",
        &[
            ("UNTIL_NEXT_SPAWN", 0),
            ("HOLD_BY_BUFF", 1),
            ("ALL_THE_TIME", 2),
            ("UNTIL_NEXT_SPAWN_SYNC_WITH_BUFF", 3),
            ("IMMEDIATELY", 4),
            ("UNTIL_NEXT_SPAWN_DECK_TRIGGER_ONCE", 5),
            ("LIMITED", 6),
        ],
        Data("require a card buff LifeType"),
    )?;
    if by_card && matches!(life, 1 | 3) {
        return Err(v.reject(
            "_lifeType",
            Data("require a lifetime without a source buff"),
        ));
    }
    Ok(life)
}
fn read(v: &mut Object<'_>, linked: Option<Kin>, filter: Option<Filter>) -> Node {
    let (to, inherit) = if linked.is_some() || filter.is_some() {
        (Target::BuffOwner, true)
    } else {
        (target(v, "_target")?, !v.bool("_donotInheritBlackboard")?)
    };
    // 31D0368 / 31CD6C4: the card-source overload reads the raw key, not the toggle.
    let by_card = matches!(filter, Some(Filter::All { buff: false, .. }));
    let key = if by_card {
        v.ignore(
            Unused::Native,
            &["_useCardBuffKey", "_filterIsInHand", "_enableMaxStackCount"],
        );
        optional_key(v, "_cardBuffKey")?
    } else if v.bool("_useCardBuffKey")? {
        Some(v.string("_cardBuffKey")?.into())
    } else {
        v.ignore(Unused::Native, &["_cardBuffKey"]);
        None
    };
    let life = life(v, by_card)?;
    Ok(Box::new(Add {
        target: to,
        linked,
        filter,
        inherit,
        ratio: v.bool("_isRatio")?,
        hand: !by_card && v.bool("_filterIsInHand")?,
        key,
        limit: !by_card && v.bool("_enableMaxStackCount")?,
        life,
    }))
}
pub(in crate::parts) fn all(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let filter = Filter::All {
        except_owner: v.bool("_exceptOwner")?,
        operators: v.bool("_exceptTokenAndTrap")?,
        buff: v.bool("_buffAsSource")?,
    };
    read(v, None, Some(filter))
}
pub(in crate::parts) fn create(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(v, None, None)
}
pub(in crate::parts) fn filtered(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    use crate::parts::target::options::{PROFESSIONS, RARITIES};
    use crate::read::Fields;
    let mask = v.mask("_rarity", RARITIES)?;
    // 31CBD38 ORs the flags, including composite entries such as TOKEN, TRAP.
    let group = v.get("_profession")?.masks(PROFESSIONS)?;
    read(v, None, Some(Filter::Profession(Some(mask), group)))
}
/// 31CF824, 2BEC93C: the deck card's data, not a deployed unit or its filter tags.
pub(in crate::parts) fn tag(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let tag = v.string("_tag")?.into();
    read(v, None, Some(Filter::Tag(tag)))
}
/// CreateCardBuffFilterByDeckBuff 31CC0E0.
pub(in crate::parts) fn deck(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = v.string("_buffKey")?.into();
    read(v, None, Some(Filter::Deck(key)))
}
/// 31CA368 uses a single profession mask and never asks for rarity.
pub(in crate::parts) fn profession(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    use crate::read::Fields;
    let group = v.mask("_profession", crate::parts::target::options::PROFESSIONS)?;
    read(v, None, Some(Filter::Profession(None, group)))
}
pub(in crate::parts) fn token(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(v, Some(Kin::Token), None)
}
/// 31D1124.
pub(in crate::parts) fn host(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(v, Some(Kin::Host), None)
}
/// CreateCardBuffWithDeckSelector 31CC900.
pub(in crate::parts) fn by_selector(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let selector = Selector::read(v, "_deckSelector")?;
    let who = target(v, "_source")?;
    read(v, None, Some(Filter::Selector(selector, who)))
}
/// CreateCardBuffByDeckSequenceOrder 31CAF54.
pub(in crate::parts) fn by_sequence_order(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let order = v.mask("_selectOrder", ORDERS)?;
    let selector = Selector::read(v, "_deckSelector")?;
    let count = v.int("_count")?;
    let use_token = v.bool("_useTokenAsSourceCard")?;
    read(
        v,
        None,
        Some(Filter::SequenceOrder {
            selector,
            order,
            count,
            use_token,
        }),
    )
}
/// CreateCardBuffWithSelectOrder 31D09A8 (allowedSource 31D0940).
pub(in crate::parts) fn by_select_order(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let order = v.mask("_selectOrder", ORDERS)?;
    let use_token = v.bool("_useTokenAsSouurceCard")?;
    let selector = Selector::read(v, "_deckSelector")?;
    let who = target(v, "_sourceType")?;
    let count = v.int("_count")?;
    if v.bool("_emitPredefinedLocationReached")? {
        return Err(v.reject(
            "_emitPredefinedLocationReached",
            Data("OnPredefinedLocationReached is not supported"),
        ));
    }
    read(
        v,
        None,
        Some(Filter::SelectOrder {
            selector,
            order,
            count,
            use_token,
            who,
        }),
    )
}
/// CreateDeckCardBuffsWithSelectOrderList 31CB494.
pub(in crate::parts) fn by_select_order_list(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let mut selectors = Vec::new();
    v.each("_selectors", &mut |v| {
        let order = v.mask("selectOrder", ORDERS)?;
        selectors.push((Selector::read(v, "deckSelector")?, order));
        Ok(())
    })?;
    let deck = if v.bool("_createDeckBuff")? {
        Some(Gift::read(v, site)?)
    } else {
        v.ignore(Unused::Native, &["_deckBuff"]);
        None
    };
    let filter = Filter::List {
        selectors,
        use_token: v.bool("_useTokenAsSouurceCard")?,
        who: target(v, "_actionSource")?,
        deck,
        cards: v.bool("_createCardBuff")?,
    };
    read(v, None, Some(filter))
}
/// CreateCardBuffMarkInAbilityBlackboard 31CCD94.
pub(in crate::parts) fn marked(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let filter = Filter::Marked {
        who: target(v, "_sourceType")?,
        ability: optional_key(v, "_abilityName")?,
        unique: super::character_info::unique(v)?,
    };
    read(v, None, Some(filter))
}
impl ActionNode for Add {
    fn allowed_source(&self) -> SourceType {
        match self.filter {
            // 31CB42C.
            Some(Filter::List { .. }) => ALL,
            Some(Filter::Marked { .. }) => ALL, // 31CCD2C
            _ => BUFF,
        }
    }
    /// BaseCreateCardBuff.DoCreateCardBuff 31CA580 uses the source override key for the stack gate.
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        given: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = s.buff else {
            return false;
        };
        if let Some(filter) = &self.filter {
            match filter {
                // CreateCardBuffWithDeckSelector 31CC900 / CollectByDeckSelector 27840C0.
                Filter::Selector(selector, who) => {
                    let Some(card) = b.operator(s, *who).and_then(|id| b.card_of(id)) else {
                        return false;
                    };
                    for c in super::deck::collect_by_selector(b, card, selector) {
                        self.add(b, c, given, source, None);
                    }
                    return true;
                }
                // CreateCardBuffByDeckSequenceOrder 31CAF54 / CollectBySelectOrder 2783C5C.
                Filter::SequenceOrder {
                    selector,
                    order,
                    count,
                    use_token,
                } => {
                    let Some(id) = b.operator(s, Target::BuffOwner) else {
                        return false;
                    };
                    let Some(card) = b.related_card(id, *use_token) else {
                        return false;
                    };
                    let cnt = b.board(given).int("cnt").unwrap_or(*count);
                    for c in super::deck::collect_by_order(b, card, selector, *order, cnt) {
                        self.add(b, c, given, source, None);
                    }
                    return true;
                }
                // CreateCardBuffWithSelectOrder 31D09A8 / CollectBySelectOrder 2783C5C.
                Filter::SelectOrder {
                    selector,
                    order,
                    count,
                    use_token,
                    who,
                } => {
                    let Some(id) = b.operator(s, *who) else {
                        return false;
                    };
                    let Some(card) = b.related_card(id, *use_token) else {
                        return false;
                    };
                    let cards = super::deck::collect_by_order(b, card, selector, *order, *count);
                    let from = self
                        .key
                        .as_deref()
                        .filter(|k| !k.is_empty())
                        .and_then(|_| b.card_of(id));
                    for &c in &cards {
                        self.add(b, c, given, source, from);
                    }
                    return !cards.is_empty();
                }
                Filter::List {
                    selectors,
                    use_token,
                    who,
                    deck,
                    cards,
                } => {
                    let Some(card) = b
                        .operator(s, *who)
                        .and_then(|id| b.related_card(id, *use_token))
                    else {
                        return false;
                    };
                    let cnt = b.board(given).int("cnt").unwrap_or(0).max(0) as usize;
                    // CollectBySelectOrderSelectorList 2783380: nothing drops a card found twice.
                    let mut found = Vec::new();
                    for (selector, order) in selectors {
                        found.extend(super::deck::collect_by_order(b, card, selector, *order, 1));
                        if found.len() > cnt {
                            found.truncate(cnt);
                            break;
                        }
                    }
                    if let Some(gift) = deck {
                        for &c in &found {
                            gift.give(b, c, given, gift.data.key.to_string());
                        }
                    }
                    if *cards {
                        for &c in &found {
                            self.add(b, c, given, source, None);
                        }
                    }
                    return !found.is_empty();
                }
                Filter::Marked {
                    who,
                    ability,
                    unique,
                } => {
                    use super::character_info::{info, named};
                    let Some(a) = named(b, s, *who, ability.as_ref()) else {
                        return false;
                    };
                    let marks = b.ability(&a).board.clone();
                    for c in b.hand(PlayerSide::Default).collect::<Vec<_>>() {
                        let data = b.card_data(c);
                        // 31CD028, 31CD044: TOKEN and TRAP.
                        if !matches!(data.profession, 128 | 256)
                            && b.board(Some(&marks)).has(&info(&data.member, *unique))
                        {
                            self.add(b, c, given, source, None);
                        }
                    }
                    return true;
                }
                _ => {}
            }
            if matches!(filter, Filter::Deck(key) if key.is_empty() || !b.is_character(source.target))
            {
                return false;
            }
            // 31D0038–013C: only the buff-source path accepts a character without a card.
            let mut from = None;
            let sides: Vec<_> = if let Filter::All { buff, .. } = filter {
                if !b.is_character(source.target) {
                    return false;
                }
                if !buff {
                    let Some(card) = b.card_of(source.target) else {
                        return false;
                    };
                    from = Some(card);
                }
                b.active_sides().collect()
            } else if b.is_character(source.target) {
                vec![b.unit(source.target).player_side]
            } else {
                vec![PlayerSide::Default]
            };
            let cards: Vec<_> = sides
                .into_iter()
                .flat_map(|side| b.hand(side))
                .filter(|&c| {
                    let data = b.card_data(c);
                    match filter {
                        // 31D02C4/2F0, 2BF7C64: compare UIDs across decks, then the whole mask.
                        Filter::All {
                            except_owner,
                            operators,
                            ..
                        } => {
                            (!except_owner
                                || data.member.card != b.character(source.target).card_uid)
                                && (!operators || data.profession & !0x27f == 0)
                        }
                        Filter::Profession(mask, group) => {
                            mask.is_none_or(|m| m & (1 << data.rarity) != 0)
                                && data.profession & !group == 0
                        }
                        Filter::Tag(tag) => data.tags.contains(tag),
                        Filter::Deck(key) => super::deck::has(b, c, key),
                        Filter::Selector(..)
                        | Filter::SequenceOrder { .. }
                        | Filter::SelectOrder { .. }
                        | Filter::List { .. }
                        | Filter::Marked { .. } => unreachable!(),
                    }
                })
                .collect();
            for c in cards {
                self.add(b, c, given, source, from);
            }
            return true;
        }
        let Some(c) = b.action_target(s, self.target).and_then(|id| {
            let wants =
                |kin| b.is_character(id) && b.character_data(id).is_token() == (kin == Kin::Host);
            if !self.linked.is_none_or(wants) {
                return None;
            }
            b.related_card(id, self.linked.is_some())
        }) else {
            return false;
        };
        self.add(b, c, given, source, None)
    }
}
impl Add {
    fn add(
        &self,
        b: &mut Battle,
        c: crate::engine::CardRef,
        given: Option<&BoardRef>,
        source: crate::engine::BuffId,
        from: Option<crate::engine::CardRef>,
    ) -> bool {
        // 31D031C vs 31D0390, 279A778–7F4: a card has no link to the originating buff.
        if from.is_none() && self.hand && !b.in_hand(c) {
            return true;
        }
        let (fallback, stack_key, owner, uid): (&str, &str, _, _) = if let Some(from) = from {
            let card = &b.card_data(from).member;
            (
                &card.character,
                &card.character,
                ObjectPtr::NULL,
                Some(card.card),
            )
        } else {
            let buffs = &b.unit(source.target).buffs;
            let own = self.key.as_deref().is_some_and(|key| !key.is_empty());
            match buffs.data(source.uid) {
                // The unit that respawned in the same list has the slot and the list of buffs now. The node still
                // holds the finished buff (31CAA30), which goes to the pool in the next frame (275AB44). Its stack
                // key is not known any more.
                None if own && !self.limit => ("", "", ObjectPtr::NULL, None),
                None => return false,
                Some(data) => {
                    let stack_key = buffs.group(source.uid).unwrap_or(&data.key);
                    if self.limit {
                        let Some(board) = buffs.board(source.uid) else {
                            return true;
                        };
                        let max = b.board(Some(board)).int("max_stack_cnt").unwrap_or(1);
                        if stack_key.is_empty()
                            || b.card(c)
                                .buffs
                                .iter()
                                .filter(|item| item.stack_key == stack_key)
                                .count() as i32
                                >= max
                        {
                            return true;
                        }
                    }
                    (&data.key, stack_key, ObjectPtr::new(b, source.target), None)
                }
            }
        };
        let key = self
            .key
            .as_deref()
            .filter(|k| !k.is_empty())
            .unwrap_or(fallback)
            .to_owned();
        let board = if self.inherit {
            b.board(given).clone()
        } else {
            Blackboard::default()
        };
        let life = match self.life {
            0 => Lifetime::Next,
            1 => Lifetime::Source(source),
            2 => Lifetime::Permanent,
            3 => Lifetime::Sync(source),
            4 => Lifetime::Immediate,
            5 => Lifetime::AllNext,
            // 279AA00: no time is set here, and one below zero does not run out (279B2AC).
            _ => Lifetime::Limited(Fp::from(-1)),
        };
        b.add_card_buff(
            c,
            CardBuff {
                checker: None,
                key,
                life,
                board,
                owner,
                uid,
                stack_key: stack_key.to_owned(),
                advance: 0,
                source: uid.is_none().then_some(source),
                ratio: self.ratio,
            },
        );
        true
    }
}
/// CreateCardBuffBySourceCard 31D26D4: from the card of one character to that of another.
#[derive(Debug)]
struct FromCard {
    source: Target,
    add: Add,
}
pub(in crate::parts) fn by_source_card(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(Unused::Native, &["_enableMaxStackCount"]);
    let key = if v.bool("_useCardBuffKey")? {
        optional_key(v, "_cardBuffKey")?
    } else {
        v.ignore(Unused::Native, &["_cardBuffKey"]);
        None
    };
    Ok(Box::new(FromCard {
        source: target(v, "_sourceType")?,
        add: Add {
            target: target(v, "_targetType")?,
            linked: None,
            filter: None,
            inherit: true,
            ratio: v.bool("_isRatio")?,
            hand: v.bool("_filterIsInHand")?,
            key,
            limit: false,
            life: life(v, true)?,
        },
    }))
}
impl ActionNode for FromCard {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        given: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let card = |who| b.action_target(s, who).and_then(|id| b.card_of(id));
        let (Some(to), Some(from), Some(buff)) = (card(self.add.target), card(self.source), s.buff)
        else {
            return false;
        };
        // 31D2958: unlike the other nodes, a card out of the hand fails this one.
        if self.add.hand && !b.in_hand(to) {
            return false;
        }
        self.add.add(b, to, given, buff, Some(from))
    }
}
/// FinishCardBuffByCard 31CE190: what the card of the holder gave, in its own deck.
#[derive(Debug)]
struct FinishByCard {
    except_owner: bool,
}
pub(in crate::parts) fn finish_by_card(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(FinishByCard {
        except_owner: v.bool("_exceptOwner")?,
    }))
}
impl ActionNode for FinishByCard {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(mine) = s.buff.and_then(|own| b.card_of(own.target)) else {
            return false;
        };
        let uid = b.card_data(mine).member.card;
        for c in b.hand(mine.side).collect::<Vec<_>>() {
            // 2790F7C: a card without buffs is not computed again.
            if self.except_owner && c == mine || b.card(c).buffs.is_empty() {
                continue;
            }
            b.card_mut(c).buffs.retain(|item| item.uid != Some(uid));
            b.recompute_card(c);
        }
        true
    }
}
#[derive(Debug)]
struct Contains {
    target: Target,
    linked: bool,
    key: String,
    read: bool,
    source: Option<Target>,
}
pub(in crate::parts) fn contains(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if v.bool("_checkSourceUid")? {
        Some(target(v, "_sourceType")?)
    } else {
        v.ignore(Unused::Native, &["_sourceType"]);
        None
    };
    Ok(Box::new(Contains {
        target: target(v, "_target")?,
        linked: v.bool("_selectTargetHostOrToken")?,
        key: v.string("_key")?.into(),
        read: v.bool("_readBuffKeyFromBlackboard")?,
        source,
    }))
}
impl ActionNode for Contains {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b
            .action_target(s, self.target)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let Some(c) = b.related_card(id, self.linked && b.character_data(id).linked != 0) else {
            return false;
        };
        let key = if self.read {
            b.board(board).text(&self.key).unwrap_or(&self.key)
        } else {
            &self.key
        };
        let uid = if let Some(source) = self.source {
            let Some(source) = b.action_target(s, source).filter(|&id| b.is_character(id)) else {
                return false;
            };
            Some(b.character(source).card_uid)
        } else {
            None
        };
        b.card(c)
            .buffs
            .iter()
            .any(|item| item.key == key && (uid.is_none() || item.uid == uid))
    }
}
/// FilterCardState.
#[derive(Debug)]
struct InState {
    target: Target,
    linked: bool,
    state: i32,
}
pub(in crate::parts) fn in_state(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(InState {
        target: target(v, "_target")?,
        linked: v.bool("_filterTokenOrHostCard")?,
        state: one_of(
            v,
            "_cardState",
            &[
                ("NONE", CardState::None as i32),
                ("READY", CardState::Ready as i32),
                ("USING", CardState::Using as i32),
                ("RESPAWNING", CardState::Respawning as i32),
                ("QUEUING", CardState::Queuing as i32),
            ],
            Data("require a card state"),
        )?,
    }))
}
impl ActionNode for InState {
    // 32F4B4C.
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    /// 32F4BB4.
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        b.action_target(s, self.target)
            .filter(|&id| b.is_character(id))
            .and_then(|id| b.related_card(id, self.linked))
            .is_some_and(|c| b.card(c).state as i32 == self.state)
    }
}

#[derive(Debug)]
enum Finish {
    Owner,
    /// FinishHostCardBuffByKey, and FinishTokenCardBuffByKey 31CDC48: both take the tokenOrHostUniqueId.
    Linked(Target, Option<String>),
    DeckUid {
        uid: String,
        key: String,
        integer: bool,
    },
    Key {
        key: Option<String>,
        all: bool,
        uid: bool,
        ignore: bool,
        only: bool,
    },
}
pub(in crate::parts) fn finish(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Finish::Owner))
}
pub(in crate::parts) fn finish_by_key(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Finish::Key {
        key: optional_key(v, "_cardBuffKey")?,
        all: v.bool("_findAllCard")?,
        uid: v.bool("_useUid")?,
        ignore: v.bool("_ignoreOwner")?,
        only: v.bool("_onlyOwner")?,
    }))
}
pub(in crate::parts) fn finish_linked(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Finish::Linked(
        target(v, "_sourceType")?,
        optional_key(v, "_cardBuffKey")?,
    )))
}

pub(in crate::parts) fn finish_uid(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(Unused::Native, &["_deckBuff"]);
    Ok(Box::new(Finish::DeckUid {
        uid: optional_key(v, "_blackBoardKey")?.unwrap_or_default(),
        key: optional_key(v, "_deckBuffKey")?.unwrap_or_default(),
        integer: v.bool("_readUIDFromInt")?,
    }))
}

impl ActionNode for Finish {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::Linked(..) | Self::DeckUid { .. } => ALL,
            _ => BUFF,
        }
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if let Self::DeckUid { uid, key, integer } = self {
            let bb = b.board(board);
            if key.is_empty() || uid.is_empty() || !bb.has(uid) {
                return false;
            }
            let uid = if *integer {
                bb.int(uid).unwrap_or_default() as u32
            } else {
                bb.text(uid)
                    .and_then(|v| v.trim().parse::<u32>().ok())
                    .unwrap_or_default()
            };
            let mut found = false;
            for side in b.active_sides() {
                if let Some(c) = b.find_card(side, uid) {
                    found = true;
                    b.finish_grants(c, key);
                }
            }
            return found;
        }
        if let Self::Linked(from, key) = self {
            let Some(c) = b
                .action_target(s, *from)
                .and_then(|id| b.related_card(id, true))
            else {
                return false;
            };
            if !b.card(c).buffs.is_empty() {
                b.card_mut(c)
                    .buffs
                    .retain(|buff| key.as_ref() != Some(&buff.key));
                b.recompute_card(c);
            }
            return true;
        }
        let Some(own) = s.buff else {
            return false;
        };
        let owner = ObjectPtr::new(b, own.target);
        let mut sides = vec![];
        match self {
            Self::Owner | Self::Key { all: true, .. } => sides.extend(b.active_sides()),
            Self::Key { ignore: true, .. } => sides.push(PlayerSide::Default),
            _ => sides.push(b.unit(own.target).player_side),
        }
        if matches!(self, Self::Key { ignore: false, .. }) && !b.is_character(own.target) {
            return false;
        }
        let uid = if matches!(
            self,
            Self::Key {
                uid: true,
                all: true,
                ..
            }
        ) {
            b.board(board)
                .text("card_uid")
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or_default()
        } else {
            0
        };
        let mine = b.card_of(own.target);
        for side in sides {
            for c in b.hand(side).collect::<Vec<_>>() {
                match self {
                    Self::Key {
                        all: true,
                        uid: true,
                        ..
                    } if b.card_data(c).member.card != uid => continue,
                    Self::Key {
                        all: false,
                        only: true,
                        ..
                    } if mine != Some(c) => continue,
                    _ => {}
                }
                let buffs = &mut b.card_mut(c).buffs;
                if buffs.is_empty() {
                    continue;
                }
                buffs.retain(|buff| match self {
                    Self::Owner => buff.source != Some(own) || buff.owner != owner,
                    Self::Key { key, .. } => key.as_ref().is_none_or(|k| k != &buff.key),
                    Self::Linked(..) | Self::DeckUid { .. } => unreachable!(),
                });
                b.recompute_card(c);
            }
        }
        true
    }
}

/// HideCardByTokenOrHostUid 31D33A4: the card of the token of a character, or of the host of a token.
#[derive(Debug)]
struct Hide {
    target: Target,
    reason: String,
    force: bool,
    show: bool,
}
pub(in crate::parts) fn hide_linked(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let show = v.bool("_isShow")?;
    let force = !show && v.bool("_force")?;
    if show {
        v.ignore(Unused::Native, &["_force"]);
    }
    Ok(Box::new(Hide {
        target: target(v, "_targetType")?,
        reason: v.string("_hiddenReason")?.into(),
        force,
        show,
    }))
}
impl ActionNode for Hide {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let card = b.action_target(s, self.target);
        let Some(c) = card.and_then(|id| b.related_card(id, true)) else {
            return false;
        };
        // Card.isHidden 2789120: a reason, or its state (278D1E4).
        let hidden = |b: &Battle| {
            let card = b.card(c);
            !card.reasons.is_empty()
                || card.stock == 0
                || matches!(card.state, CardState::None | CardState::Using)
        };
        // 2788FFC, 27892F8.
        if hidden(b) != self.show && !self.force {
            return false;
        }
        let reasons = &mut b.card_mut(c).reasons;
        if self.show {
            reasons.remove(&self.reason);
            // 27890F8: another reason or its state keeps it hidden.
            if !hidden(b) {
                b.notify_deck(c.side);
            }
        } else {
            // 2789324: the reason that it has now hides it.
            reasons.insert(self.reason.clone());
            b.notify_deck(c.side);
        }
        true
    }
}
