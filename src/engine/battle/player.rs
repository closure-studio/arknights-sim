use super::{BattleController, Fp, Game, PlayerSide};
use crate::engine::{InstanceId, ObjectPtr};
use crate::entity::{Character, Unit};
use crate::stage::{
    Run,
    squad::{Command, Request},
};
use crate::trace::Event;

const EPS: Fp = Fp::from_raw(42_950);

pub(in crate::engine) enum Reason {
    ReachExit = 1,
    Withdraw = 4,
}

#[derive(Clone, Copy)]
enum State {
    Ready,
    Using(InstanceId),
    Respawning(Fp),
}

impl State {
    fn code(self) -> u8 {
        match self {
            Self::Ready => 1,
            Self::Using(..) => 2,
            Self::Respawning(_) => 3,
        }
    }
}

#[derive(Clone)]
struct Card {
    state: State,
    finishes: u32,
}

#[derive(Clone)]
pub(super) struct Player {
    cost: i32,
    remaining: Fp,
    cards: Vec<Card>,
    next: usize,
    retry: Vec<Request>,
}

impl Player {
    pub(super) fn new(run: &Run) -> Self {
        Self {
            cost: run.initial.clamp(0, run.cap),
            remaining: run.period,
            cards: vec![
                Card {
                    state: State::Ready,
                    finishes: 0
                };
                run.squad.len()
            ],
            next: 0,
            retry: Vec::new(),
        }
    }
}

impl Game {
    pub fn cost(&self) -> i32 {
        self.player.cost
    }

    fn card_event(&self, index: usize, from: u8) -> Event {
        let op = &self.run.squad[index];
        let card = &self.player.cards[index];
        Event::Card {
            card: op.member.card,
            from,
            to: card.state.code(),
            period: op.panel.respawn().raw_value(),
            finishes: card.finishes,
        }
    }
}

impl BattleController {
    pub(super) fn prepare_cards(&mut self) {
        for i in 0..self.running_game().player.cards.len() {
            let event = self.running_game().card_event(i, 0);
            self.record(event);
        }
        let run = &self.running_game().run;
        let start = Event::Start {
            cost: run.initial,
            cap: run.cap,
            limit: run.limit,
        };
        self.record(start);
    }

    fn set_card(&mut self, index: usize, state: State) {
        let game = self.running_game();
        let card = &mut game.player.cards[index];
        let from = card.state.code();
        card.state = state;
        let event = game.card_event(index, from);
        self.record(event);
    }

    fn add_cost(&mut self, delta: i32) {
        let g = self.running_game();
        let cost = g.player.cost.saturating_add(delta).clamp(0, g.run.cap);
        g.player.cost = cost;
        if cost == g.run.cap {
            g.player.remaining = g.run.period;
        }
        self.record(Event::Cost { cost });
    }

    // PrecisePeriodicTimer.Next carries the remainder (3E6F3CC); card waits use exact FP.
    pub(in crate::engine) fn update_player(&mut self) {
        let dt = self.delta_play_time_fp();
        let g = self.running_game();
        if g.player.cost < g.run.cap && g.run.period > EPS {
            g.player.remaining = g.player.remaining - dt;
            while self.running_game().player.remaining < EPS {
                let g = self.running_game();
                g.player.remaining = g.player.remaining + g.run.period;
                self.add_cost(1);
            }
        }
        for i in 0..self.running_game().player.cards.len() {
            let card = &mut self.running_game().player.cards[i];
            if let State::Respawning(t) = &mut card.state {
                *t = *t - dt;
                if *t <= Fp::from(0) {
                    self.set_card(i, State::Ready);
                }
            }
        }
    }

    pub(in crate::engine) fn replay_operations(&mut self) {
        let now =
            self.fixed_play_time() + Fp::from_raw(super::FIXED_DELTA_TIME_FP.raw_value() / 2) + EPS;
        let mut pending = std::mem::take(&mut self.running_game().player.retry);

        loop {
            let g = self.running_game();
            let Some(&req) = g.run.operations.get(g.player.next) else {
                break;
            };
            if req.stamp > now {
                break;
            }
            g.player.next += 1;
            pending.push(req);
        }
        // Retry entries precede newly due logs. A spawn also clears earlier failed
        // withdrawals for the same signature (ReplayController 270BE48–270BF0C).
        let mut i = 0;
        while i < pending.len() {
            let req = pending[i];
            if !self.execute(req) {
                i += 1;
                continue;
            }
            pending.remove(i);
            if matches!(req.command, Command::Spawn { .. }) {
                for j in (0..i).rev() {
                    if pending[j].index == req.index
                        && matches!(pending[j].command, Command::Withdraw)
                    {
                        pending.remove(j);
                        i -= 1;
                    }
                }
            }
        }
        self.running_game().player.retry = pending;
    }

    fn execute(&mut self, req: Request) -> bool {
        // Replay withdraws an incompatible occupant before checking affordability.
        if let Command::Spawn { tile, .. } = req.command {
            let cards = &self.game().expect("replay requires a game").player.cards;
            let occupant = cards.iter().find_map(|card| match card.state {
                State::Using(id) if self.character(id).tile == tile => Some(id),
                _ => None,
            });
            if let Some(id) = occupant {
                self.withdraw(id);
            }
        }
        let i = req.index;
        let g = self.running_game();
        let card = &g.player.cards[i];
        match (req.command, card.state) {
            (Command::Withdraw, State::Using(id)) => {
                self.withdraw(id);
            }
            (Command::Spawn { tile, direction }, State::Ready) => {
                let op = &g.run.squad[i];
                let mut panel = op.panel;
                let price = i64::from(panel.cost()) * (2 + i64::from(card.finishes.min(2))) / 2;
                let cost = price.clamp(0, i64::from(g.run.cap)) as i32;
                if g.player.cost < cost {
                    return false;
                }
                let occupied = g
                    .player
                    .cards
                    .iter()
                    .filter(|c| matches!(c.state, State::Using(..)))
                    .count();
                if occupied >= g.run.limit {
                    return false;
                }
                panel.0[crate::engine::Panel::COST] = Fp::from(cost).raw_value();
                let born_remaining = op.born;
                let card = op.member.card;
                let id = self.allocate(PlayerSide::Default, None);
                let uid = self.instance_uid(id);
                self.record(Event::Allocate { uid });
                let unit = self.new_unit(id, panel);
                self.record_panels(uid, &unit, Some(i));
                self.born_character(
                    id,
                    Character {
                        unit,
                        card: i,
                        tile,
                        direction,
                        born_remaining,
                    },
                );
                let c = self.character(id);
                self.record(Event::Deploy {
                    uid,
                    card,
                    row: c.tile.row,
                    col: c.tile.col,
                    direction: c.direction,
                });
                self.add_cost(-cost);
                self.record(Event::CostMod { uid, delta: -cost });
                self.set_card(i, State::Using(id));
            }
            _ => return false,
        }
        true
    }

    fn withdraw(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        let delta = self.character(id).unit.panel.cost() / 2;
        self.add_cost(delta);
        self.record(Event::CostMod { uid, delta });
        self.finish_me(id, Reason::Withdraw);
    }

    pub(in crate::engine) fn record_panels(
        &mut self,
        uid: u32,
        unit: &Unit,
        operator: Option<usize>,
    ) {
        if self.trace().is_none() {
            return;
        }
        self.record(Event::Init {
            uid,
            slots: Box::new(unit.panel),
        });
        if let Some(i) = operator {
            let character = self.running_game().run.squad[i].member.character.clone();
            self.record(Event::Preset { uid, character });
        }
        self.record(Event::Panel {
            uid,
            hp: unit.hp.raw_value(),
            slots: Box::new(unit.panel),
        });
    }

    pub(in crate::engine) fn finish_me(&mut self, id: InstanceId, reason: Reason) {
        let allocation = ObjectPtr::new(self, id);
        let uid = self.instance_uid(id);
        let host = self.unit(id).host;
        self.stop_all_battle_coroutines(host);
        self.set_coroutine_host_active(host, false);
        match reason {
            Reason::ReachExit => {
                let (x, y) = self.enemy(id).map_position();
                // _OnUnitDestroyed casts to Enemy before _VerifyEnemy (2A36148–2A361B0).
                self.on_unit_destroyed(id);
                self.reduce_life_point();
                if allocation.lock(self).is_none() {
                    return;
                }
                let g = self.running_game();
                let event = Event::Finish {
                    uid,
                    position: (x.to_bits(), y.to_bits()),
                    counts: g.counts(),
                    life: g.life_point(),
                };
                let pool = g.pool_host;
                self.record(event);
                // Enemy.OnReset (2B87378) writes 1 s; specific exit animations are not admitted.
                self.invoke_async_fixed_seconds(
                    Some(pool),
                    move |battle| {
                        if let Some(id) = allocation.lock(battle) {
                            battle.recycle_enemy(id);
                        }
                    },
                    1.0,
                );
            }
            Reason::Withdraw => {
                let c = self.character(id);
                let (i, from, hp, period) = (
                    c.card,
                    c.state(),
                    c.unit.hp.raw_value(),
                    c.unit.panel.respawn(),
                );
                self.record(Event::CharFinish {
                    uid,
                    reason: reason as i32,
                    hp,
                });
                self.record(Event::CharState { uid, from, to: -1 });
                self.set_card(i, State::Respawning(period));
                self.running_game().player.cards[i].finishes += 1;
                self.record(Event::CharRecycle { uid });
                self.recycle_slot(id);
            }
        }
    }
}
