use super::{BattleController, Fp, Game, HALF_FIXED_DELTA_TIME_FP, PlayerSide, Reason};
use crate::engine::{
    BuffEvent, InstanceId, Modifier, PeriodicTicker, PrecisePeriodicTimer, UnitTweens,
};
use crate::entity::{Action, Attribute, BattleSide, Character};
use crate::stage::{
    GridPosition, Member, Run,
    squad::{Command, Request},
};
use crate::trace::Event;
use std::sync::Arc;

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
    period: Fp,
}

#[derive(Clone)]
pub(super) struct Player {
    cost: i32,
    timer: PrecisePeriodicTimer,
    cards: Vec<Card>,
    next: usize,
    retry: Vec<Request>,
}

impl Player {
    pub(super) fn new(run: &Run) -> Self {
        Self {
            cost: run.initial.clamp(0, run.cap),
            timer: PrecisePeriodicTimer::new(run.period),
            cards: run
                .squad
                .iter()
                .map(|op| Card {
                    state: State::Ready,
                    finishes: 0,
                    period: op.panel.get(Attribute::RespawnTime),
                })
                .collect(),
            next: 0,
            retry: Vec::new(),
        }
    }
}

impl Game {
    pub(super) fn deployed(&self) -> impl Iterator<Item = InstanceId> + '_ {
        self.player.cards.iter().filter_map(|c| match c.state {
            State::Using(id) => Some(id),
            _ => None,
        })
    }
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
            period: card.period.raw_value(),
            finishes: card.finishes,
        }
    }
}

impl BattleController {
    /// Whether the registered characters take all places. UnitManager counts one from its birth
    /// (2BD4668) to its recycle (2BD48BC), so a dead one keeps its place until then. All are of
    /// the one player that has a squad.
    fn full(&self) -> bool {
        let run = &self.game().expect("only a game deploys").run;
        let characters = self.units().filter(|&(id, _)| !self.is_enemy(id));
        let taken = characters.filter(|&(id, _)| run.squad[self.character(id).card].occupies);
        taken.count() >= run.limit
    }

    /// The deployed operators with the squad member each came from. An operator leaves the list
    /// when it dies or withdraws, and a redeployed one has a new ID.
    pub fn operators(&self) -> impl Iterator<Item = (InstanceId, &Member)> + '_ {
        self.game.iter().flat_map(move |game| {
            let member = |id| &game.run.squad[self.character(id).card].member;
            game.deployed().map(move |id| (id, member(id)))
        })
    }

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
            g.player.timer.restart();
        }
        self.record(Event::Cost { cost });
    }

    /// ModifyCost 26D45A8, of which `source` is the source (26ED2F4).
    pub(crate) fn modify_cost(&mut self, source: Option<InstanceId>, delta: i32) {
        // get_isPlaying (26D46AC): the frame in which the battle ends goes on without it.
        if self.running_game().result.is_some() {
            return;
        }
        if let Some(source) = source {
            let event = BuffEvent::OutputModifier;
            self.raise_modifier(event, source, &mut Modifier::default());
        }
        // get_isCancelled 29CEE7C, before SetCost (26ED310-31C).
        if delta != 0 {
            self.add_cost(delta);
        }
        let uid = source.map_or(0, |id| self.instance_uid(id));
        self.record(Event::CostMod { uid, delta });
    }

    /// BattleCostManager.UpdateCost 2734274.
    pub(in crate::engine) fn update_cost(&mut self, dt: Fp) {
        let g = self.running_game();
        if g.cost_lock != 0 || g.player.cost >= g.run.cap {
            return;
        }
        g.player.timer.update(dt);
        while self.running_game().player.timer.next() {
            self.add_cost(1);
        }
    }

    /// Deck.OnFixedUpdate 2789354. The wait of a card compares without a tolerance.
    pub(in crate::engine) fn update_deck(&mut self, dt: Fp) {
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

    /// ReplayController.Tick 270B6FC, whose correction of the time is that of its constructor
    /// (270B690-270B6DC).
    pub(in crate::engine) fn replay_operations(&mut self) {
        let now = self.fixed_play_time() + HALF_FIXED_DELTA_TIME_FP;
        let player = &mut self.running_game().player;
        let mut pending = std::mem::take(&mut player.retry);

        loop {
            let g = self.running_game();
            let Some(&req) = g.run.operations.get(g.player.next) else {
                break;
            };
            // 270B948.
            if Fp::from_float(req.stamp).above(now) {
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
        let g = self.running_game();
        if g.retry_failed_logs {
            g.player.retry = pending;
        }
    }

    fn execute(&mut self, req: Request) -> bool {
        // Replay withdraws the occupant of the tile before any check, so also for a spawn that is
        // then refused (270BC8C-BE18).
        if let Command::Spawn { tile, .. } = req.command {
            let occupant = self
                .game()
                .unwrap()
                .deployed()
                .find(|&id| self.character(id).tile == tile);
            if let Some(id) = occupant {
                self.withdraw(id);
            }
        }
        let i = req.index;
        match (req.command, self.running_game().player.cards[i].state) {
            (Command::Withdraw, State::Using(id)) => {
                self.withdraw(id);
                true
            }
            (Command::Skill, State::Using(id)) => self.use_skill(id),
            (
                Command::Spawn {
                    tile,
                    direction,
                    ground,
                },
                State::Ready,
            ) => self.deploy(i, tile, direction, ground),
            _ => false,
        }
    }

    fn deploy(&mut self, i: usize, tile: GridPosition, direction: u8, ground: bool) -> bool {
        let tracing = self.trace().is_some();
        let full = self.full();
        let g = self.running_game();
        let run = Arc::clone(&g.run);
        let card = &g.player.cards[i];
        let op = &run.squad[i];
        // 279C27C-2B0.
        if op.occupies && full {
            return false;
        }
        if !g.run.stage.map.admits_operator(tile) {
            return false;
        }
        let mut panel = op.panel;
        let price =
            i64::from(panel.int(Attribute::Cost)) * (2 + i64::from(card.finishes.min(2))) / 2;
        let cost = price.clamp(0, i64::from(run.cap)) as i32;
        if g.player.cost < cost {
            return false;
        }
        panel.set(Attribute::Cost, Fp::from(cost));
        let again = card.finishes > 0;
        let height = if ground { 0. } else { run.highland };
        self.build_count += 1;
        let count = self.build_count;
        let preset = tracing.then(|| op.member.character.clone());
        let id = self.allocate(PlayerSide::Default, None);
        let uid = self.instance_uid(id);
        self.record(Event::Allocate { uid });
        let mut unit = self.new_unit(id, panel, BattleSide::Ally, Some(op.combat.clone()));
        unit.time_groups(again);
        if let Some(skill) = &op.skill {
            unit.start_sp(&skill.config);
        }
        let granted = self.attach_talents(id, &mut unit, (&op.talents, op.member.card));
        self.record_panels(uid, &unit, preset);
        let mut character = Character {
            unit,
            card: i,
            built_at: self.fixed_play_time(),
            built_hatred: Character::built_hatred(count, self.fixed_play_time()),
            tile,
            direction,
            born_remaining: op.born,
            escape: Fp::from(0),
            blocked: Vec::new(),
            granted,
            listeners: Vec::new(),
            toggled: None,
            search: PeriodicTicker::new(3),
            blocks: ground.then_some(BattleSide::Enemy),
            height,
            action: Action::Idle,
            stopped: false,
            skill: op.skill.clone(),
        };
        let starts = run.stage.starts_beside(tile.col);
        let table = &mut self.tweens;
        character.face_born(starts, &mut UnitTweens { table, unit: id });
        self.born_character(id, character);
        self.listen_auras(id);
        self.raise_born(id, &op.commons);
        // Its trait comes last (Character.OnBorn 2B699FC-A3C).
        for passive in &op.own_trait {
            self.new_buff(id, Some(id), passive);
        }
        let c = self.character(id);
        self.record(Event::Deploy {
            uid,
            card: op.member.card,
            row: c.tile.row,
            col: c.tile.col,
            direction: c.direction,
        });
        self.modify_cost(Some(id), -cost);
        self.set_card(i, State::Using(id));
        true
    }

    fn withdraw(&mut self, id: InstanceId) {
        let character = self.character(id);
        let (price, card) = (character.unit.int(Attribute::Cost), character.card);
        let op = &self.running_game().run.squad[card];
        // 2B60750-A8C, at most the cost of the first deployment.
        let refund = (price as f32 * op.refund).floor() as i32;
        let refund = refund.min(op.panel.int(Attribute::Cost));
        self.modify_cost(Some(id), refund);
        self.finish_me(id, Reason::Withdraw);
    }

    pub(super) fn return_card(&mut self, i: usize) {
        let period = self.running_game().player.cards[i].period;
        self.set_card(i, State::Respawning(period));
        self.running_game().player.cards[i].finishes += 1;
    }
}
