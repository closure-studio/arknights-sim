use super::{BattleController, Fp, Game, HALF_FIXED_DELTA_TIME_FP, PlayerSide, Reason};
use crate::engine::{InstanceId, ObjectPtr, PeriodicTicker, PrecisePeriodicTimer};
use crate::entity::{Attribute, BattleSide, Character, Flags, Kept, Panel};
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
    shared: crate::engine::Blackboard,
    skill_count: i32,
    state: State,
    finishes: u32,
    period: Fp,
    /// As [`Game::pooled`].
    pooled: Vec<Kept>,
    /// The projectiles that the deployments of the operator manage.
    managed: Vec<ObjectPtr>,
}

#[derive(Clone)]
pub(super) struct Player {
    pub cost: i32,
    /// CostStatus.maxCost.
    pub max_cost: i32,
    pub timer: PrecisePeriodicTimer,
    /// How many operators there can be (m_characterLimitDict).
    pub limit: i32,
    pub life_point: i32,
    pub temp_life_point: i32,
    cards: Vec<Card>,
    next: usize,
    retry: Vec<Request>,
}

impl Player {
    pub(super) fn kept(&self) -> impl Iterator<Item = &Kept> {
        self.cards.iter().flat_map(|card| &card.pooled)
    }
    pub(super) fn managed(&mut self, card: usize) -> &mut Vec<ObjectPtr> {
        &mut self.cards[card].managed
    }
    pub(super) fn new(run: &Run) -> Self {
        Self {
            cost: run.initial.clamp(0, run.cap),
            max_cost: run.cap,
            limit: run.limit as i32,
            life_point: run.stage.max_life_point,
            temp_life_point: 0,
            timer: PrecisePeriodicTimer::new(run.period),
            cards: run
                .squad
                .iter()
                .map(|op| Card {
                    shared: Default::default(),
                    skill_count: 0,
                    state: State::Ready,
                    finishes: 0,
                    period: op.panel.get(Attribute::RespawnTime),
                    pooled: Vec::new(),
                    managed: Vec::new(),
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
    pub fn life_point(&self) -> i32 {
        self.player.life_point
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
        let game = self.game().expect("only a game deploys");
        let run = &game.run;
        let allies = self.tables().of_side(BattleSide::Ally).iter();
        let characters = allies.filter(|&&id| !self.is_enemy(id));
        let taken = characters.filter(|&&id| run.squad[self.character(id).card].occupies);
        taken.count() as i32 >= game.player.limit
    }

    /// The deployed operators with the squad member each came from. An operator leaves the list
    /// when it dies or withdraws, and a redeployed one has a new ID.
    pub fn operators(&self) -> impl Iterator<Item = (InstanceId, &Member)> + '_ {
        self.game.iter().flat_map(move |game| {
            let member = |id| &game.run.squad[self.character(id).card].member;
            game.deployed().map(move |id| (id, member(id)))
        })
    }

    /// Loading makes the operator of each card as a dummy and recycles it (N1, uids 1-2n before F0), so the
    /// first deployment finds what that one has [`Kept`]. This does it with a copy of the
    /// battle, whose counters begin after all that.
    pub(super) fn preload_cards(&mut self) {
        let run = Arc::clone(&self.running_game().run);
        for (i, op) in run.squad.iter().enumerate() {
            let mut loading = self.clone();
            loading.records = None;
            let id = loading.allocate(PlayerSide::Default, None);
            let tile = GridPosition { row: 0, col: 0 };
            loading.init_character(id, i, op.panel, (tile, 0, true), true);
            let mut kept = loading.unit(id).kept((0., 0.));
            // Handles and UIDs of the preload copy do not belong to this battle.
            kept.parts.clear();
            (kept.object, kept.last) = (0, None);
            self.pool_character(i, kept);
        }
    }

    pub(crate) fn pool_character(&mut self, card: usize, kept: Kept) {
        self.running_game().player.cards[card].pooled.push(kept);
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

    pub(crate) fn shared_data(&mut self, id: InstanceId) -> &mut crate::engine::Blackboard {
        let card = self.character(id).card;
        &mut self.running_game().player.cards[card].shared
    }
    pub(super) fn skill_count(&self, id: InstanceId) -> i32 {
        self.player().cards[self.character(id).card].skill_count
    }
    pub(super) fn count_skill(&mut self, id: InstanceId) {
        let card = self.character(id).card;
        self.running_game().player.cards[card].skill_count += 1;
    }

    pub(super) fn player(&self) -> &Player {
        &self.game().expect("only a game has a player").player
    }

    fn set_card(&mut self, index: usize, state: State) {
        let game = self.running_game();
        let card = &mut game.player.cards[index];
        let from = card.state.code();
        card.state = state;
        let event = game.card_event(index, from);
        self.record(event);
    }

    /// BattleCostManager.UpdateCost 2734274.
    pub(in crate::engine) fn update_cost(&mut self, dt: Fp) {
        let g = self.running_game();
        if g.cost_lock != 0 || g.player.cost >= g.player.max_cost {
            return;
        }
        g.player.timer.update(dt);
        while self.running_game().player.timer.next() {
            self.set_cost(self.player().cost + 1);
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
                .find(|&id| self.character(id).tile == tile && self.alive(id));
            if let Some(id) = occupant {
                self.withdraw(id);
            }
        }
        let i = req.index;
        match (req.command, self.running_game().player.cards[i].state) {
            // 26DD030.
            (Command::Withdraw, State::Using(id)) if self.alive_or_dying(id) => {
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
        self.build_count += 1;
        let id = self.allocate(PlayerSide::Default, None);
        let uid = self.instance_uid(id);
        self.record(Event::Allocate { uid });
        self.init_character(id, i, panel, (tile, direction, ground), false);
        self.born(id, Self::bear_unit);
        let c = self.character(id);
        self.record(Event::Deploy {
            uid,
            card: op.member.card,
            row: c.tile.row,
            col: c.tile.col,
            direction: c.unit.direction,
        });
        self.modify_cost(Some(id), -cost);
        // One that is gone already leaves the card as it was (2787C04).
        if self.alive_or_dying(id) {
            self.set_card(i, State::Using(id));
        }
        true
    }

    /// Character.BuildAt 2B5EB20 up to the end of Entity.Init 27BCA6C: `id` becomes the operator of the card
    /// `i`. Until its state machine starts no request changes its HP (27BD378), which are those that its object
    /// has kept.
    fn init_character(
        &mut self,
        id: InstanceId,
        i: usize,
        panel: Panel,
        (tile, direction, ground): (GridPosition, u8, bool),
        dummy: bool,
    ) {
        let (now, count) = (self.fixed_play_time(), self.build_count);
        let game = self.running_game();
        let run = Arc::clone(&game.run);
        let op = &run.squad[i];
        let card = &mut game.player.cards[i];
        let kept = card.pooled.pop().unwrap_or_default();
        let combat = op.combat.clone();
        let class = Arc::clone(&op.class);
        let mut unit = self.new_unit(id, class, panel, BattleSide::Ally, combat, kept);
        unit.attributes.flags = Flags::new(&op.immunities);
        unit.talents = op
            .talents
            .iter()
            .cloned()
            .map(crate::entity::TalentInstance::new)
            .collect();
        unit.direction = direction;
        if let Some(skill) = &op.skill {
            unit.start_sp(&skill.config);
        }
        let character = Character {
            unit,
            card: i,
            built_at: now,
            built_hatred: Character::built_hatred(count, now),
            tile,
            born_remaining: Fp::from(0),
            blocked: Vec::new(),
            search: PeriodicTicker::new(3),
            blocks: ground.then_some(BattleSide::Enemy),
            height: if ground { 0. } else { run.highland },
            skill: op.skill.clone(),
        };
        self.place_character(id, character);
        let preset = self.trace().map(|_| op.member.character.clone());
        self.init(id, dummy, preset);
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

    /// Character.UpdateHatred 2B65E74, as of now.
    pub(crate) fn update_hatred(&mut self, id: InstanceId) {
        let count = self.build_count;
        let character = self.character_mut(id);
        character.built_hatred = Character::built_hatred(count, character.built_at);
    }

    /// Card.OnRecycle 278F09C. That of an operator which goes while it is built is not in use yet.
    pub(crate) fn return_card(&mut self, i: usize) {
        let card = &self.running_game().player.cards[i];
        if let State::Using(_) = card.state {
            let period = card.period;
            self.set_card(i, State::Respawning(period));
            self.running_game().player.cards[i].finishes += 1;
        }
    }
}
