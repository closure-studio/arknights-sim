//! Deck (2784C7C). Cards have stable slots; only the hand order is sorted.
use super::{BattleController, Fp, InstanceId, PlayerSide as Side};
use crate::engine::{Arg, BattleEvent};
use crate::entity::{
    Attribute, TalentSpec,
    card::{Card, CardBuff, CardState as State, DeckInit, Lifetime, Policy},
};
use crate::stage::squad::CharacterData;
use crate::trace::Event;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CardRef {
    pub side: Side,
    pub slot: usize,
}
#[derive(Clone)]
pub(super) struct Deck {
    auras: Vec<(crate::entity::card::Aura, bool)>,
    aura_lock: bool,
    dirty: bool,
    sort: bool,
    combos: Vec<crate::parts::card::managed::Combo>,
    cards: Vec<Card>,
    order: Vec<usize>,
    uids: BTreeMap<u32, usize>,
    pub step: Fp,
    pub cap: Fp,
    pub overrides: BTreeMap<u32, (i32, i32)>,
    pub override_source: Option<(String, u32)>,
}
impl Default for Deck {
    fn default() -> Self {
        Self {
            auras: vec![],
            aura_lock: false,
            dirty: false,
            sort: false,
            combos: Vec::new(),
            cards: Vec::new(),
            order: Vec::new(),
            uids: BTreeMap::new(),
            step: Fp::from_float(0.5),
            cap: Fp::from(2),
            overrides: BTreeMap::new(),
            override_source: None,
        }
    }
}
impl Deck {
    pub fn add(&mut self, data: usize, spec: &CharacterData) {
        let slot = self.cards.len();
        assert!(self.uids.insert(spec.member.card, slot).is_none());
        self.order.push(slot);
        let token = spec.token.as_ref();
        let stock = token.filter(|t| !t.infinite).map_or(1, |t| t.initial);
        let class = crate::parts::card::class(token);
        self.cards.push(Card {
            holds: Vec::new(),
            assignment: spec.assignment.clone(),
            managed: Vec::new(),
            class,
            policy: (class.policy)(token),
            data,
            snapshot: spec.panel,
            before_hand: spec.panel,
            state: State::None,
            period: Fp::default(),
            timer_period: Fp::default(),
            remaining: None,
            finishes: 0,
            deployed: 0,
            stock,
            max_deploy: 1,
            max_stack: 1,
            queued: 0,
            recharged: 0,
            reasons: spec
                .hidden
                .then(|| "deck_default_hidden".to_owned())
                .into_iter()
                .collect(),
            host_present: spec.linked == 0 || token.is_none(),
            excluded: spec.excluded,
            ignore_limit: false,
            stopped: false,
            disabled: false,
            scale: Fp::from(1),
            delta: 0,
            cap_offset: Fp::default(),
            combo: false,
            combo_unchanged: false,
            advance: 0,
            buffs: vec![],
            grants: vec![],
            base: spec.deployment.clone(),
            origin_cost: 0,
            add_count: true,
            condition: spec.deployment.clone(),
            ignore_respawning: false,
            invalid: false,
        });
    }
}
impl Card {
    // Card.Init 278E914–9A8 and ResetRespawnTime 2787140 use the panel, not card buffs.
    fn reset_timer_period(&mut self) {
        self.timer_period = Fp::from(self.snapshot.int(Attribute::RespawnTime).max(0));
    }
    pub fn reset_respawn(&mut self, wait: bool) {
        self.reset_timer_period();
        self.remaining = Some(if wait {
            self.timer_period
        } else {
            Fp::default()
        });
    }
    pub fn restart(&mut self) {
        self.timer_period = self.period;
        self.remaining = Some(self.period);
    }
}

impl BattleController {
    pub(crate) fn find_card(&self, side: Side, uid: u32) -> Option<CardRef> {
        let players = &self.game()?.players;
        let side = players.resolve(side);
        let slot = *players.by_side.get(&side)?.deck.uids.get(&uid)?;
        Some(CardRef { side, slot })
    }
    pub(crate) fn card(&self, c: CardRef) -> &Card {
        &self.game().unwrap().player(c.side).deck.cards[c.slot]
    }
    pub(crate) fn card_mut(&mut self, c: CardRef) -> &mut Card {
        &mut self.running_game().player_mut(c.side).deck.cards[c.slot]
    }
    pub(crate) fn card_of(&self, id: InstanceId) -> Option<CardRef> {
        if !self.is_character(id) {
            return None;
        }
        let ch = self.character(id);
        self.find_card(ch.unit.player_side, ch.card_uid)
    }
    pub(crate) fn card_data(&self, c: CardRef) -> &CharacterData {
        &self.game().unwrap().run.squad[self.card(c).data]
    }
    // 2788E54 iterates m_cardMap (stable slots), not the sorted hand.
    pub(crate) fn reveal_cards(&mut self, alias: Option<&str>, reason: &str) -> bool {
        let mut hidden = false;
        for side in self.active_sides() {
            for slot in 0..self.game().unwrap().player(side).deck.cards.len() {
                let c = CardRef { side, slot };
                if alias.is_some_and(|key| self.card_data(c).alias != key) {
                    continue;
                }
                let reasons = &mut self.card_mut(c).reasons;
                // 2788FFC: hidden before the call, even if another reason remains.
                hidden |= !reasons.is_empty();
                reasons.remove(reason);
                if alias.is_some() {
                    return hidden;
                }
            }
        }
        hidden
    }
    pub(crate) fn hand(&self, side: Side) -> impl Iterator<Item = CardRef> + '_ {
        let g = self.game().unwrap();
        let side = g.players.resolve(side);
        g.player(side)
            .deck
            .order
            .iter()
            .map(move |&slot| CardRef { side, slot })
    }
    pub(crate) fn related_card(&self, id: InstanceId, linked: bool) -> Option<CardRef> {
        if !linked {
            return self.card_of(id);
        }
        if !self.is_character(id) {
            return None;
        }
        let uid = self.character_data(id).linked;
        if uid == 0 {
            return None;
        }
        self.find_card(self.unit(id).player_side, uid)
    }
    /// Character.RechargeToken 2B61244 and ResetTokenRespawnTime 2B614CC.
    pub(crate) fn token_card(&self, id: InstanceId) -> Option<CardRef> {
        if !self.is_character(id) || self.character_data(id).linked == 0 {
            return None;
        }
        self.related_card(id, !self.character_data(id).is_token())
            .filter(|&c| self.card_data(c).is_token())
    }
    pub(crate) fn notify_deck(&mut self, side: Side) {
        self.mode.clone().on_card_list_changed(self, side);
    }
    pub(crate) fn deck_aura(&mut self, side: Side, aura: crate::entity::card::Aura, add: bool) {
        let deck = &mut self.running_game().player_mut(side).deck;
        if deck.aura_lock {
            return;
        }
        deck.aura_lock = true;
        let mut rows = std::mem::take(&mut deck.auras);
        if add {
            rows.push((aura, false));
            rows.sort_by(|(x, _), (y, _)| {
                x.group()
                    .encode_utf16()
                    .cmp(y.group().encode_utf16())
                    .then_with(|| x.priority().cmp(&y.priority()))
            });
            let mut last = None;
            for (row, active) in &mut rows {
                let selected = last.as_deref() != Some(row.group());
                if selected {
                    row.enable(self);
                } else if *active {
                    row.disable(self);
                }
                *active = selected;
                last = Some(row.group().to_owned());
            }
        } else if let Some(i) = rows
            .iter()
            .rposition(|(a, _)| std::sync::Arc::ptr_eq(a, &aura))
        {
            if rows.remove(i).1 {
                aura.disable(self);
            }
        }
        let deck = &mut self.running_game().player_mut(side).deck;
        deck.auras = rows;
        deck.aura_lock = false;
    }
    pub(crate) fn refresh_respawn(&mut self, c: CardRef) {
        let card = self.card_mut(c);
        if let Some(t) = card.remaining {
            card.remaining = Some((t + card.period - card.timer_period).max(Fp::default()));
        }
        card.timer_period = card.period;
        self.mode.clone().on_card_list_changed(self, c.side);
    }
    pub(super) fn linked_card(&self, c: CardRef) -> Option<CardRef> {
        let uid = self.card_data(c).linked;
        if uid == 0 {
            return None;
        }
        self.find_card(c.side, uid)
    }
    pub(crate) fn transition(&mut self, c: CardRef, to: State) {
        let from = self.card(c).state;
        if from == to {
            return;
        }
        let held = self.mode.kind() == 4 && self.in_hand(c);
        self.card_mut(c).state = to;
        let card = self.card(c);
        self.record(Event::Card {
            card: self.card_data(c).member.card,
            from: from as u8,
            to: to as u8,
            period: card.timer_period.raw_value(),
            finishes: card.finishes,
        });
        if self.mode.kind() == 4 && held != self.in_hand(c) {
            self.hand_changed(c, !held);
        }
    }
    // 2B5FBB0/2B6DD78. Data is shared by the card, not by an old allocation of the owner.
    pub(crate) fn assign_card_data(&mut self, id: InstanceId, c: CardRef) {
        let Some(rows) = self.card(c).assignment.clone() else {
            return;
        };
        if let Some(talents) = &rows.talents {
            assert_eq!(talents.len(), self.unit(id).talents.len());
            self.assign_talents(id, self.unit(id).dummy, Some(talents));
        }
        self.assign_dynamic(id, &rows.dynamics);
    }
    /// MakeDummy (279B320/B92C). Both passes use real pool handles.
    fn preview(&mut self, c: CardRef, first: bool, modifiers: &mut Vec<(CardRef, TalentSpec)>) {
        let id = self.make_dummy(c);
        if first {
            self.mode.clone().preprocess_character_card(self, id);
            self.assign_card_data(id, c);
            for talent in &self.unit(id).talents {
                let spec = &talent.spec;
                if !talent.valid || spec.mode.is_some() {
                    continue;
                }
                let Some(modifier) = spec.class.deck_modifier() else {
                    continue;
                };
                if let Some(priority) = modifier.priority(&spec.data.board) {
                    let name = spec
                        .ability
                        .map(|a| &self.ability(&self.unit(id).parts[a.0]).meta.name);
                    let old = modifiers.iter_mut().find(|(source, row)| {
                        self.card_data(*source).member.character
                            == self.card_data(c).member.character
                            && name.is_some()
                            && row.ability == spec.ability
                    });
                    if let Some((source, row)) = old {
                        if row
                            .class
                            .deck_modifier()
                            .unwrap()
                            .priority(&row.data.board)
                            .is_some_and(|p| p < priority)
                        {
                            *source = c;
                            *row = spec.clone();
                        }
                        continue;
                    }
                }
                modifiers.push((c, spec.clone()));
            }
        } else {
            self.assign_card_data(id, c);
            let mut snapshot = self.unit(id).attributes.raw;
            for row in crate::entity::ATTRIBUTES {
                snapshot.set(row.attribute, self.unit(id).get(row.attribute));
            }
            self.card_mut(c).snapshot = snapshot;
            let held: Vec<_> = self
                .unit(id)
                .talents
                .iter()
                .filter(|t| t.valid && t.spec.mode.is_none())
                .map(|t| t.spec.clone())
                .collect();
            for spec in held {
                spec.class.hold(self, c, &spec);
            }
            if self.has_skill(id) {
                self.skill_event(id, crate::entity::SkillEvent::Dummy(c));
            }
            for first in [true, false] {
                for (source, spec) in modifiers.iter() {
                    let modifier = spec.class.deck_modifier().unwrap();
                    if modifier.price_first() == first {
                        modifier.apply(self, *source, c, spec);
                    }
                }
            }
            self.global_card_grants(c, id);
            self.card_mut(c).before_hand = self.card(c).snapshot;
            self.refresh_card_snapshot(c);
            self.card_mut(c).origin_cost = self.card(c).snapshot.int(Attribute::Cost);
        }
        self.release_dummy(id);
    }
    /// 2797000 / 279BCB4. A hand edge makes a fresh dummy for each grant, in reverse order.
    pub(crate) fn hand_changed(&mut self, c: CardRef, entered: bool) {
        for i in (0..self.card(c).grants.len()).rev() {
            let Some(grant) = self.card(c).grants.get(i) else {
                continue;
            };
            if !(if entered {
                grant.in_hand
            } else {
                grant.off_hand
            }) {
                continue;
            }
            let given = grant.given.clone();
            let id = self.make_dummy(c);
            self.new_buff(id, None, &given, None);
            self.release_dummy(id);
        }
    }
    pub(crate) fn refresh_card_snapshot(&mut self, c: CardRef) {
        let card = self.card_mut(c);
        card.snapshot = card.before_hand.with_grants(&card.grants);
        self.recompute_card(c);
    }
    pub(super) fn build_decks(&mut self) {
        let sides: Vec<_> = self
            .running_game()
            .players
            .by_side
            .keys()
            .copied()
            .collect();
        let mut modifiers = Vec::new();
        for &side in &sides {
            let mut cards: Vec<_> = self.hand(side).collect();
            cards.sort_by_key(|&c| self.card_data(c).is_token());
            self.running_game().player_mut(side).deck.order =
                cards.iter().map(|c| c.slot).collect();
            for c in cards {
                self.preview(c, true, &mut modifiers);
            }
        }
        let mut init = DeckInit::default();
        for (_, spec) in &modifiers {
            spec.class
                .deck_modifier()
                .unwrap()
                .init(&spec.data.board, &mut init);
        }
        // 2734654: the deck modifies the original option, not the provisional player balance.
        let initial = self.running_game().run.initial.wrapping_add(init.initial);
        for side in sides {
            // _GenerateDeckDict 26D79A0: the first inactive entry terminates this loop.
            if self.inactive_players.contains(&side) {
                break;
            }
            // 26EBA10: add the deck offset to the signed level option, not the bounded preview.
            let rules = &self.stage().rules;
            let limit = rules.limit.wrapping_add(rules.deck_limit(side));
            let player = self.running_game().player_mut(side);
            player.limit = limit.clamp(0, 99);
            player.min_cost = init.minimum().min(player.max_cost);
            player.cost = initial.clamp(player.min_cost, player.max_cost);
            if let Some(cap) = init.cap {
                player.deck.cap = cap;
            }
            for c in self.hand(side).collect::<Vec<_>>() {
                self.preview(c, false, &mut modifiers);
                self.card_mut(c).reset_timer_period();
                let token = self.card_data(c).token.clone();
                if token.is_some_and(|t| !t.infinite) {
                    let card = self.card_mut(c);
                    card.max_deploy = card.stock.max(card.snapshot.int(Attribute::MaxDeployCount));
                    card.max_stack = card
                        .max_deploy
                        .max(card.snapshot.int(Attribute::MaxDeckStackCnt));
                }
                for board in self.stage().rules.card_boards(self.card_data(c)) {
                    self.card_mut(c).buffs.push(CardBuff {
                        checker: None,
                        advance: 0,
                        stack_key: String::new(),
                        key: String::new(),
                        board,
                        ratio: false,
                        owner: crate::engine::ObjectPtr::NULL,
                        uid: None,
                        source: None,
                        life: Lifetime::Permanent,
                    });
                }
                self.recompute_card(c);
                self.transition(c, State::Ready);
            }
            self.mode.clone().preprocess_deck_cards(self, side);
            self.sort_hand(side);
        }
        self.mode.clone().preprocess_player_deck_list(self);
        self.emit(BattleEvent::DeckCreated, None::<InstanceId>, Arg::Nothing);
    }
    /// 2D91A88, 2D94920. The initial Ready events precede sorting.
    pub(crate) fn sort_hand(&mut self, side: Side) {
        let mut order = std::mem::take(&mut self.running_game().player_mut(side).deck.order);
        let key = |slot| {
            let c = CardRef { side, slot };
            let d = self.card_data(c);
            (
                d.preset,
                d.member.card & 0xe000_0000 == 0x2000_0000,
                self.card_cost(c),
                d.profession,
                d.member.character.as_str(),
            )
        };
        crate::sort::legacy_sort(&mut order, |a, b| key(*a).cmp(&key(*b)));
        self.running_game().player_mut(side).deck.order = order;
    }
    pub(crate) fn card_shared(&mut self, c: CardRef) -> &mut super::player::SharedData {
        let data = self.card(c).data;
        &mut self.running_game().players.shared[data]
    }
    pub(crate) fn card_board(&mut self, c: CardRef) -> &mut crate::engine::Blackboard {
        &mut self.card_shared(c).board
    }
    pub(crate) fn override_prices(
        &mut self,
        side: Side,
        key: String,
        prices: &[(u32, i32)],
        minimum: i32,
    ) -> bool {
        let frame = self.fixed_frame_cnt();
        let deck = &mut self.running_game().player_mut(side).deck;
        if deck.override_source.is_some() || prices.is_empty() {
            return false;
        }
        deck.override_source = Some((key, frame));
        deck.overrides = prices
            .iter()
            .map(|&(uid, price)| (uid, (price, minimum)))
            .collect();
        true
    }
    /// BattleController.SortDeckRuntime 26E34F8 / Deck.Compare 278ACF4, not the initial order.
    pub(crate) fn sort_runtime(&mut self, side: Side) {
        let mut order = std::mem::take(&mut self.running_game().player_mut(side).deck.order);
        order.sort_by_key(|&slot| {
            let c = CardRef { side, slot };
            (self.card_cost(c), self.card_data(c).profession & !639 != 0)
        });
        self.running_game().player_mut(side).deck.order = order;
    }
    pub(crate) fn prices_changed(&mut self, side: Side, prices: &[(u32, i32)], notify: bool) {
        self.sort_runtime(side);
        self.running_game().player_mut(side).deck.dirty = true;
        self.mode.clone().on_card_list_changed(self, side);
        if notify {
            for &(uid, _) in prices {
                self.mode.clone().on_card_location_reached(self, side, uid);
            }
        }
    }
    pub(crate) fn remove_price(&mut self, c: CardRef) {
        let uid = self.card_data(c).member.card;
        self.running_game()
            .player_mut(c.side)
            .deck
            .overrides
            .remove(&uid);
    }
    pub(crate) fn finish_grants(&mut self, c: CardRef, key: &str) {
        let old = self.card(c).grants.len();
        self.card_mut(c).grants.retain(|g| g.key != key);
        if self.card(c).grants.len() != old {
            self.refresh_card_snapshot(c);
        }
        let deck = &mut self.running_game().player_mut(c.side).deck;
        if deck
            .override_source
            .as_ref()
            .is_some_and(|(source, _)| source == key)
        {
            deck.override_source = None;
            deck.overrides.clear();
        }
    }
    /// Raw override before multiplication (278CB78); both casts round down separately.
    pub(crate) fn card_cost(&self, c: CardRef) -> i32 {
        let g = self.game().unwrap();
        let deck = &g.player(c.side).deck;
        let d = self.card_data(c);
        let card = self.card(c);
        if d.token.as_ref().is_some_and(|t| t.rally) {
            return 0;
        }
        let raw = (card.class.price)(
            card,
            deck.step,
            deck.cap,
            deck.overrides.get(&d.member.card).copied(),
        );
        (Fp::from(raw) * card.scale)
            .as_int()
            .saturating_add(card.delta)
            .clamp(0, g.players.cost_ceil)
    }
    pub(crate) fn hidden_by_state(&self, c: CardRef) -> bool {
        let card = self.card(c);
        card.stock == 0
            || matches!(card.state, State::None | State::Using)
            || self.card_data(c).is_token() && !card.host_present
    }
    /// Deck.Card.isInHand 278D368, isShow 278D3EC: the cooldown does not hide a card.
    pub(crate) fn in_hand(&self, c: CardRef) -> bool {
        let card = self.card(c);
        card.reasons.is_empty()
            && !self.hidden_by_state(c)
            && (!card.excluded
                || self
                    .card_data(c)
                    .token
                    .as_ref()
                    .is_some_and(|t| t.ignore_excluded))
    }
    pub(crate) fn shown_in_list(&self, c: CardRef) -> bool {
        self.card(c).reasons.is_empty()
            && !self.hidden_by_state(c)
            && !self.card_data(c).token.as_ref().is_some_and(|t| t.hidden)
    }
    pub(crate) fn available_card(&self, c: CardRef) -> bool {
        let card = self.card(c);
        self.in_hand(c)
            && !card.invalid
            && (matches!(card.state, State::Ready | State::Queuing)
                || card.state == State::Respawning && card.ignore_respawning)
    }
    pub(crate) fn max_deployed(&self, c: CardRef) -> bool {
        let card = self.card(c);
        self.card_data(c)
            .token
            .as_ref()
            .is_some_and(|t| !t.infinite)
            && !card.ignore_limit
            && card.deployed >= card.max_deploy
    }
    /// Draw 27883B4: the callers here all pass false for forceReduceRemainingCnt, and those with
    /// dontUpdateState draw freely, which leaves [`Self::card_drawn`].
    pub(super) fn draw(&mut self, c: CardRef, free: bool) {
        let t = self.card_data(c).token.clone();
        let card = self.card_mut(c);
        if t.as_ref().is_some_and(|t| !t.infinite) && !free {
            card.stock -= 1;
        }
        match card.policy {
            Policy::Unique => self.transition(c, State::Using),
            Policy::Default => {
                card.restart();
                self.transition(c, State::Respawning);
            }
            Policy::Queued => {
                if card.queued > 0 && card.queued >= card.stock {
                    self.transition(c, State::Respawning);
                }
            }
        }
        self.card_drawn(c);
    }
    /// Deck.OnCardDrawn, 2788514.
    pub(super) fn card_drawn(&mut self, c: CardRef) {
        let mut combos = std::mem::take(&mut self.running_game().player_mut(c.side).deck.combos);
        for combo in &mut combos {
            combo.drawn(self, c);
        }
        self.running_game().player_mut(c.side).deck.combos = combos;
    }
    pub(crate) fn register_combo(&mut self, c: CardRef, combo: crate::parts::card::managed::Combo) {
        self.running_game()
            .player_mut(c.side)
            .deck
            .combos
            .push(combo);
    }
    pub(crate) fn recycle_card(&mut self, c: CardRef) {
        let deck = &mut self.running_game().player_mut(c.side).deck;
        deck.dirty = true;
        deck.sort |= deck.auras.iter().any(|r| r.1);
        let t = self.card_data(c).token.clone();
        let card = self.card(c);
        match card.policy {
            Policy::Unique if card.state == State::Using => {
                self.transition(c, State::Respawning);
                let card = self.card_mut(c);
                card.restart();
                card.finishes += u32::from(card.add_count);
            }
            Policy::Queued => {
                let state = if card.queued < card.stock {
                    State::Queuing
                } else {
                    State::Respawning
                };
                if state != card.state {
                    self.transition(c, state);
                    self.card_mut(c).restart();
                }
            }
            _ => {}
        }
        self.mode
            .clone()
            .on_card_recycle(self, c.side, self.card_data(c).member.card);
        if t.is_some() {
            if !self.card(c).ignore_limit {
                self.card_mut(c).deployed -= 1;
            }
        } else if let Some(link) = self.linked_card(c) {
            self.card_mut(link).host_present = false;
        }
    }
    pub(crate) fn gain_token(&mut self, side: Side, key: &str, count: i32, finish: bool) {
        for active in self
            .active_sides()
            .filter(|s| side == Side::Default || *s == side)
        {
            for slot in 0..self.game().unwrap().player(active).deck.cards.len() {
                let c = CardRef { side: active, slot };
                let d = self.card_data(c);
                if d.is_token() && d.member.character == key {
                    self.recharge(c, count, finish, false, Some(true));
                    self.notify_deck(active);
                    break; // 2786C50 stops even if the first matching card refused the charge.
                }
            }
        }
        if side == Side::Default || self.game().unwrap().players.current == side {
            self.emit(
                crate::engine::BattleEvent::PredefinedLocation,
                None,
                crate::engine::Arg::Location(key.into()),
            );
        }
    }
    pub(crate) fn recharge(
        &mut self,
        c: CardRef,
        count: i32,
        on_finish: bool,
        refresh: bool,
        force: Option<bool>,
    ) -> bool {
        let Some(t) = self.card_data(c).token.clone() else {
            return false;
        };
        let card = self.card_mut(c);
        if t.infinite || (t.recharge_once && !on_finish && card.recharged > 0) {
            return false;
        }
        if let Some(deploy) = force {
            card.max_stack += count;
            if deploy {
                card.max_deploy += count;
            }
        }
        if t.recharge_once {
            card.recharged += 1;
        }
        card.stock = (if refresh { count } else { card.stock + count }).min(card.max_stack);
        if on_finish && t.policy == Policy::Queued {
            card.queued = (card.queued + count).min(card.stock).max(0);
        }
        true
    }
    pub(crate) fn add_card_buff(&mut self, c: CardRef, buff: CardBuff) {
        self.card_mut(c).buffs.push(buff);
        self.recompute_card(c);
    }
    pub(crate) fn recompute_card(&mut self, c: CardRef) {
        let old = self.card_cost(c);
        let mut buffs = std::mem::take(&mut self.card_mut(c).buffs);
        buffs.retain(|b| match b.life {
            Lifetime::Source(id) | Lifetime::Sync(id) => {
                b.owner.lock(self).is_some() && self.has_buff(id)
            }
            _ => true,
        });
        let card = self.card_mut(c);
        crate::parts::card::modifier::apply(card, &buffs);
        buffs.retain(|b| b.life != Lifetime::Immediate);
        card.buffs = buffs;
        if old != self.card_cost(c) {
            let deck = &mut self.running_game().player_mut(c.side).deck;
            deck.sort |= deck.auras.iter().any(|r| r.1);
        }
    }
    pub(super) fn consume_card_buffs(&mut self, c: CardRef) {
        let special = self.card(c).advance & 1 != 0;
        let old = self.card(c).grants.len();
        self.card_mut(c)
            .grants
            .retain(|g| !g.next || special && g.ignore_special);
        if self.card(c).grants.len() != old {
            self.refresh_card_snapshot(c);
        }
        let last = self.card(c).buffs.len();
        for i in (0..last).rev() {
            let Some(buff) = self.card(c).buffs.get(i) else {
                continue;
            };
            match buff.life {
                Lifetime::Next => {
                    self.card_mut(c).buffs.remove(i);
                }
                Lifetime::AllNext => {
                    let key = buff.key.clone();
                    for entry in self.hand(c.side).collect::<Vec<_>>() {
                        self.card_mut(entry).buffs.retain(|b| b.key != key);
                        self.recompute_card(entry);
                    }
                }
                Lifetime::Sync(id) => {
                    if self.has_buff(id) {
                        self.unstack_buff(id, 1, true, true);
                    }
                }
                _ => {}
            }
        }
        self.recompute_card(c);
    }
    /// Deck.OnFixedUpdate 2789354, Deck.Card.OnTick 278965C.
    pub(in crate::engine) fn update_deck(&mut self, side: Side, dt: Fp) {
        let mut i = 0;
        while let Some(&slot) = self.running_game().player(side).deck.order.get(i) {
            i += 1;
            let c = CardRef { side, slot };
            let card = self.card_mut(c);
            let queued = card.policy == Policy::Queued;
            if matches!(card.state, State::Respawning | State::Queuing) {
                if card.disabled {
                    // MarkInvalid 3E6EF08 stores -1 as the period, too.
                    (card.remaining, card.timer_period) = (None, Fp::from(-1));
                } else if !card.stopped {
                    // 3E6EF8C: a timer invalidated while disabled has already expired.
                    card.remaining = card
                        .remaining
                        .map(|t| t - dt)
                        .filter(|t| *t > Fp::default());
                    if card.remaining.is_none() {
                        if queued && card.queued > 0 {
                            card.queued -= 1;
                        }
                        if queued && card.queued > 0 {
                            card.restart();
                            self.transition(c, State::Queuing);
                        } else {
                            self.transition(c, State::Ready);
                        }
                    }
                }
            }
            let buffs = &mut self.card_mut(c).buffs;
            let n = buffs.len();
            for i in (0..n).rev() {
                if let Lifetime::Limited(left) = &mut buffs[i].life {
                    if *left < Fp::default() {
                        continue;
                    }
                    *left = *left - dt;
                    if *left <= Fp::default() {
                        buffs.remove(i);
                    }
                }
            }
            if n != buffs.len() {
                self.recompute_card(c);
            }
            let mut holds = std::mem::take(&mut self.card_mut(c).holds);
            for hold in &mut holds {
                hold.class.tick(self, c, hold.state.as_mut().write(), dt);
            }
            self.card_mut(c).holds = holds;
        }
        let deck = &mut self.running_game().player_mut(side).deck;
        let sort = std::mem::take(&mut deck.sort);
        let dirty = std::mem::take(&mut deck.dirty);
        if sort {
            self.sort_runtime(side);
        }
        if dirty || sort {
            let deck = &mut self.running_game().player_mut(side).deck;
            deck.aura_lock = true;
            for (a, active) in deck.auras.clone() {
                if active {
                    a.dirty(self);
                }
            }
            self.running_game().player_mut(side).deck.aura_lock = false;
            self.notify_deck(side);
        }
    }
}
