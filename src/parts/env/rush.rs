//! Act44SideBattleManager 288D74C: what the balls touch fills a score, and a full score starts the rush time.
use super::*;
use crate::engine::{Buff, CardRef, GameResult, PlayerSide, Reason};
use crate::entity::{
    AbilityBuff,
    card::{CardBuff, CardState, Grant, Lifetime},
};

#[cfg(test)]
mod tests;

const CARD_BUFF: &str = "deploy_card_buff"; // 288FB8C
const DECK_BUFF: &str = "deploy_deck_buff"; // 288FCE0
const TEMPLATE: &str = "act44side_deploy_cnt_free"; // 288FCF0
const PACK: &str = "trap_252_pckstp"; // 288D098
const ROAD: &str = "tile_bnspck_road"; // 288DD80
const TRAP_OR_TOKEN: i32 = 0x180; // 288E2F4, 288F0C4
/// The modes of the traps and of the tiles.
const NORMAL: usize = 0;
const RUSH: usize = 1;
const SCORED: usize = 2; // 288E298

struct Rush(Arc<BuffData>);

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    o.ignore(
        Unused::Battle,
        &["_screenEffectKey", "_cardBuffEffectPluginKey"],
    );
    // 288FCB4
    let mut data = BuffData::from(Buff {
        key: DECK_BUFF.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(TEMPLATE.into());
    let data = load.compile(o, &[buff::Request::Own(data.into())])?;
    Ok(Arc::new(Rush(data.into_iter().next().unwrap())))
}

#[derive(Clone)]
struct State {
    deck_buff: Arc<BuffData>,
    /// m_curGameStage is RUSHTIME.
    rush: bool,
    /// m_rushTimer and m_rushTimeDuration
    timer: f32,
    duration: f32,
    score: i32,
    /// m_totalScore, m_originTotalScore and m_totalScoreAddEachTime
    total: i32,
    origin: i32,
    more: i32,
    /// m_curProgressMultiValue
    multi: i32,
    enemy: i32,
    character: i32,
    cost: i32,
    respawn: f32,
    /// m_maxPlayTime of the extra type
    limit: Option<i32>,
    /// m_bonusTileEffectDict
    tiles: Vec<(Grid, f32)>,
    /// pckstpList, once somebody has asked for it, and m_activePckstpIndex
    packs: Option<Vec<ObjectPtr>>,
    active: Option<usize>,
    /// m_chosenCardDeployCntFree and m_cardRespawnTimeDecNeeded
    chosen: Vec<CardRef>,
    placed: Vec<CardRef>,
}
fn state<'b>(b: &'b mut B, key: &str) -> &'b mut State {
    b.manager_state(key).expect("its environment is there")
}

impl Manager for Rush {}
impl Component for Rush {
    /// 288D7E0 and 288DC04
    fn init(&self, b: &mut B, me: Part) {
        let system = b.environment(me.uid).unwrap();
        let key = system.def.key.clone();
        let own = b.board(Some(&system.board));
        let int = |key, absent| own.int(key).unwrap_or(absent);
        let total = int("total_score", 1000);
        let tiles = b.all_tiles().filter(|&at| &*b.tile(at).key == ROAD);
        let made = State {
            deck_buff: self.0.clone(),
            rush: false,
            timer: 0.,
            duration: own.number("duration").unwrap_or(30.),
            score: int("init_score", 1),
            total,
            origin: total,
            more: int("total_score_add_each_time", 1000),
            multi: 1,
            enemy: int("enemy_score", 10),
            character: int("character_score", 50),
            cost: int("cost", 0),
            respawn: own.number("respawn_dec_racio").unwrap_or(-0.5),
            limit: (int("level", 0) != 0).then(|| int("times", 10)),
            tiles: tiles.map(|at| (at, 0.)).collect(),
            packs: None,
            active: None,
            chosen: vec![],
            placed: vec![],
        };
        b.env_state(me).add(made);
        type On = fn(&mut B, &str, Id, CardRef);
        let heard: [(BattleEvent, On); 2] = [
            (BattleEvent::UnitBorn, born),
            (BattleEvent::UnitFinish, finished),
        ];
        for (event, act) in heard {
            let key = key.clone();
            let listener = move |b: &mut B, (id, _): (Option<Id>, crate::engine::Arg)| {
                let Some(id) = id.filter(|&id| b.is_character(id)) else {
                    return;
                };
                let card = b.find_card(PlayerSide::Default, b.character(id).card_uid);
                if let Some(card) = card.filter(|_| state(b, &key).rush) {
                    act(b, &key, id, card);
                }
            };
            b.env_listen(me.uid, event, Arc::new(listener));
        }
    }
    /// 288DE80
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let key = b.environment(me.uid).unwrap().def.key.clone();
        let own = state(b, &key);
        if own.rush {
            own.timer += dt.as_float();
            if own.timer > own.duration {
                end(b, &key, true);
            }
        }
        // 288E034
        for i in 0..state(b, &key).tiles.len() {
            let (at, left) = &mut state(b, &key).tiles[i];
            *left = (*left - dt.as_float()).max(0.);
            let (at, left) = (*at, *left);
            let operator = |id| b.character_data(id).profession & TRAP_OR_TOKEN == 0;
            let mode = if left > 1e-4 {
                SCORED
            } else if b.bottom(at).is_some_and(operator) {
                RUSH
            } else {
                NORMAL
            };
            b.switch_tile(at, mode);
        }
        // 288E540
        let zero = Fp::default();
        let limit = state(b, &key).limit.filter(|&limit| limit > 0);
        if limit.is_some_and(|limit| !zero.below(Fp::from(limit) - b.fixed_play_time())) {
            b.finish_game(GameResult::Win, false, None);
        }
    }
}
/// 288FF6C
fn born(b: &mut B, key: &str, _: Id, card: CardRef) {
    let own = state(b, key);
    if let Some(at) = own.chosen.iter().position(|&other| other == card) {
        own.placed.push(card);
        own.chosen.remove(at);
    }
}
/// 28901E8
fn finished(b: &mut B, key: &str, id: Id, card: CardRef) {
    let moved = b.unit(id).finish_reason == Some(Reason::MoveLikeRespawnSelf);
    let own = state(b, key);
    let Some(at) = own.placed.iter().position(|&other| other == card) else {
        return;
    };
    if moved {
        free_card(b, key, card, true);
        return;
    }
    own.placed.remove(at);
    // 288FDC4
    let respawn = own.respawn;
    let board = with(b, key, &[("respawn_time", respawn)]);
    b.add_card_buff(card, card_buff("", board, true));
}
/// Blackboard.Of the environment's board, with more entries.
fn with(b: &B, key: &str, more: &[(&str, f32)]) -> Blackboard {
    let mut board = b.board(b.env_board(key)).clone();
    for &(key, value) in more {
        board.put(key, BlackboardValue::Number(value));
    }
    board
}
fn card_buff(key: &str, board: Blackboard, ratio: bool) -> CardBuff {
    CardBuff {
        checker: None,
        key: key.into(),
        life: Lifetime::Next,
        board,
        owner: ObjectPtr::NULL,
        uid: None,
        stack_key: String::new(),
        advance: 0,
        source: None,
        ratio,
    }
}
/// _CreateDeployCardBuff 288F998 and _CreateDeployDeckBuff 288FBDC
fn free_card(b: &mut B, key: &str, card: CardRef, without_sp: bool) {
    let cost = state(b, key).cost as f32;
    let board = with(b, key, &[("dont_occupy_deploy_cnt", 1.), ("value", cost)]);
    b.add_card_buff(card, card_buff(CARD_BUFF, board, false));
    let sp: &[_] = if without_sp { &[("sp", 0.)] } else { &[] };
    let board = Arc::new(with(b, key, sp));
    let data = state(b, key).deck_buff.clone();
    b.card_mut(card).grants.push(Grant {
        key: DECK_BUFF.into(),
        given: AbilityBuff { data, board },
        in_hand: false,
        off_hand: false,
        next: false,
        ignore_special: false,
        on_switch: true,
    });
    b.refresh_card_snapshot(card);
}
/// pckstpList 288CDD8, which looks for them once (288CE64)
fn packs(b: &mut B, key: &str) -> Vec<ObjectPtr> {
    if let Some(known) = &state(b, key).packs {
        return known.clone();
    }
    let all = b.tables().of_type(false).iter();
    let own = all.filter(|&&id| *b.unit_key(id) == *PACK);
    let found: Vec<_> = own.map(|&id| ObjectPtr::new(b, id)).collect();
    state(b, key).packs = Some(found.clone());
    found
}
/// 288EB88
fn switch_packs(b: &mut B, key: &str, mode: usize, except: Option<usize>) {
    for (i, pack) in packs(b, key).into_iter().enumerate() {
        let id = pack.lock(b).filter(|_| except != Some(i));
        // Unit.SwitchMode does nothing for an index without a mode (2BC7A1C-30).
        if let Some(id) = id.filter(|&id| b.unit(id).other_mode(mode).is_some()) {
            b.switch_ability_mode(id, mode, false, b.alive_or_reborn(id), false);
        }
    }
}
/// _StartRushTime 288EDB8
fn start(b: &mut B, key: &str) {
    let packs = packs(b, key);
    let on = |pack: &ObjectPtr| pack.lock(b).is_some_and(|id| b.unit(id).mode == RUSH);
    let active = packs.iter().position(on); // 288ECCC
    let own = state(b, key);
    (own.rush, own.timer, own.active) = (true, 0., active);
    own.chosen.clear();
    own.placed.clear();
    switch_packs(b, key, RUSH, None);
    give_card(b, key);
}
/// _StartRushTimeBonusToCostMostCard 288EF6C: the last of the dearest cards.
fn give_card(b: &mut B, key: &str) {
    let ready = |&card: &CardRef| {
        let own = b.card(card);
        b.card_data(card).profession & TRAP_OR_TOKEN == 0
            && own.reasons.is_empty()
            && own.buffs.iter().all(|buff| buff.key != CARD_BUFF)
            && own.state == CardState::Ready
    };
    let cards = b.hand(PlayerSide::Default).filter(ready);
    if let Some(card) = cards.max_by_key(|&card| b.card_cost(card)) {
        free_card(b, key, card, false);
        state(b, key).chosen.push(card);
    }
}
/// _EndRushTime 288EA74
fn end(b: &mut B, key: &str, except_active: bool) {
    let own = state(b, key);
    own.timer = 0.;
    let except = own.active.filter(|_| except_active);
    switch_packs(b, key, NORMAL, except);
    // 288F410
    for i in (0..b.tables().of_type(false).len()).rev() {
        let Some(&id) = b.tables().of_type(false).get(i) else {
            continue;
        };
        let card = b.find_card(PlayerSide::Default, b.character(id).card_uid);
        if card.is_some_and(|card| state(b, key).placed.contains(&card)) {
            b.withdraw(id, false, false, true);
        }
    }
    for card in std::mem::take(&mut state(b, key).chosen) {
        b.card_mut(card).buffs.retain(|buff| buff.key != CARD_BUFF);
        b.recompute_card(card);
        b.finish_grants(card, DECK_BUFF);
    }
    let own = state(b, key);
    own.placed.clear();
    // 288F780
    (own.score, own.total, own.multi) = (0, own.origin, 1);
    own.rush = false;
}
impl B {
    /// rushTimeRemainingRate 288D288, and None if the manager is not there.
    pub(in crate::parts) fn rush_left(&mut self, key: &str) -> Option<f32> {
        let own = self.manager_state::<State>(key)?;
        Some((1. - own.timer / own.duration).clamp(0., 1.))
    }
    pub(in crate::parts) fn in_rush(&mut self, key: &str) -> Option<bool> {
        Some(self.manager_state::<State>(key)?.rush)
    }
    /// EndRushTimeByBoss 2890AE8, which does not ask for the stage. False without the manager.
    pub(in crate::parts) fn end_rush(&mut self, key: &str) -> bool {
        let known = self.in_rush(key).is_some();
        if known {
            end(self, key, false);
        }
        known
    }
    /// TouchWithEntityGainScore 28906D0 and _GainScore 288F7F4. False without the manager.
    pub(in crate::parts) fn touch_for_score(&mut self, key: &str, id: Id, time: f32) -> bool {
        let Some((enemy, character)) = self
            .manager_state::<State>(key)
            .map(|own| (own.enemy, own.character))
        else {
            return false;
        };
        let score = if self.is_enemy(id) {
            enemy
        } else {
            let at = self.root_tile(id);
            let mut tiles = state(self, key).tiles.iter_mut();
            if let Some((_, left)) = tiles.find(|(tile, _)| Some(*tile) == at) {
                *left = time;
            }
            character * self.block_cnt(id)
        };
        let own = state(self, key);
        own.score += score;
        if own.score < own.total {
            return true;
        }
        own.score -= own.total;
        if own.multi <= 8 {
            own.total += own.more;
            own.multi += 1;
        }
        if own.rush {
            own.timer = 0.; // 288F3A4
            give_card(self, key);
        } else {
            start(self, key);
        }
        true
    }
}
