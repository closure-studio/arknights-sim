//! Player-owned resources. The active set affects ticking and broadcasts, not lookup.
use super::deck::Deck;
use super::{BattleController, Fp, Game, InstanceId, PlayerSide as Side, Reason};
use crate::engine::{Blackboard, ObjectPtr, PrecisePeriodicTimer};
use crate::stage::{GridPosition, Member, Run, squad::CharacterData};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub(crate) struct SharedData {
    pub board: Blackboard,
    // 29F1130: a projectile keeps this object even if the card replaces the slot.
    pub extra: Option<crate::engine::heap::Handle<Box<dyn crate::entity::PartState>>>,
    pub skill_count: i32,
    pub build_count: i32,
    pub death_count: i32,
    pub last_reason: Option<Reason>,
    pub origin: Option<GridPosition>,
}

#[derive(Clone)]
pub(super) struct Players {
    pub current: Side,
    pub by_side: BTreeMap<Side, Player>,
    /// Unlike life access, accumulation does not remap DEFAULT (26EDA4C).
    pub losses: BTreeMap<Side, [i32; 2]>,
    pub shared: Vec<SharedData>,
    pub cost_ceil: i32,
    cost_period: f32,
    pub no_increase: bool,
    pub negative_scale: Fp,
    pub deploy_delta: i32,
    pub deploy_min: i32,
}

#[derive(Clone)]
pub(crate) struct Player {
    pub cost: i32,
    pub max_cost: i32,
    pub min_cost: i32,
    pub timer: PrecisePeriodicTimer,
    pub limit: i32,
    pub occupied: i32,
    pub life_point: i32,
    pub temp_life_point: i32,
    pub(super) deck: Deck,
    rates: Vec<Rate>,
}

#[derive(Clone)]
struct Rate {
    source: ObjectPtr,
    priority: i32,
    factor: f32,
    locked: bool,
}

impl Players {
    pub fn new(run: &Run) -> Self {
        let current = run.current;
        let mut by_side = BTreeMap::new();
        by_side.insert(current, Player::new(run));
        for (i, spec) in run.squad.iter().enumerate() {
            let side = if spec.side == Side::Default {
                current
            } else {
                spec.side
            };
            let player = by_side.entry(side).or_insert_with(|| Player::new(run));
            // NPCs and objects placed by an enemy have no card.
            if spec.placed.is_none() && spec.member.card != 0 && !spec.npc {
                player.deck.add(i, spec);
            }
        }
        Self {
            current,
            by_side,
            losses: BTreeMap::new(),
            shared: run
                .squad
                .iter()
                .map(|d| SharedData {
                    board: d.shared.clone(),
                    ..SharedData::default()
                })
                .collect(),
            cost_ceil: run.cost_ceil,
            cost_period: run.period.as_float(),
            no_increase: false,
            negative_scale: Fp::from_float(0.5),
            deploy_delta: run.deploy_delta,
            deploy_min: run.deploy_min,
        }
    }
    pub fn resolve(&self, side: Side) -> Side {
        if side == Side::Default {
            self.current
        } else {
            side
        }
    }
}
impl Player {
    fn new(run: &Run) -> Self {
        Self {
            cost: run.initial.clamp(0, run.cap),
            max_cost: run.cap,
            min_cost: 0,
            timer: PrecisePeriodicTimer::new(run.period),
            limit: run.limit as i32,
            occupied: 0,
            life_point: run.stage.max_life_point,
            temp_life_point: 0,
            deck: Deck::default(),
            rates: Vec::new(),
        }
    }
}
impl Game {
    pub(crate) fn player(&self, side: Side) -> &Player {
        &self.players.by_side[&self.players.resolve(side)]
    }
    pub(super) fn player_mut(&mut self, side: Side) -> &mut Player {
        let side = self.players.resolve(side);
        self.players
            .by_side
            .get_mut(&side)
            .expect("side of a registered player")
    }
    pub fn cost(&self) -> i32 {
        self.player(Side::Default).cost
    }
    pub fn life_point(&self) -> i32 {
        self.player(Side::Default).life_point
    }
}
impl BattleController {
    /// A player input is ordered independently of the sorted deck (2D91A88).
    pub fn operators(&self) -> impl Iterator<Item = (InstanceId, &Member)> + '_ {
        self.game.iter().flat_map(move |game| {
            game.run
                .squad
                .iter()
                .enumerate()
                .filter(|(_, d)| !d.is_token() && !d.preset)
                .flat_map(move |(data, spec)| {
                    self.tables()
                        .of_type(false)
                        .iter()
                        .copied()
                        .filter(move |&id| self.character(id).data == data && self.unfinished(id))
                        .map(move |id| (id, &spec.member))
                })
        })
    }
    pub(crate) fn character_data(&self, id: InstanceId) -> &CharacterData {
        &self.game().expect("character in a game").run.squad[self.character(id).data]
    }
    pub(crate) fn shared(&self, id: InstanceId) -> &SharedData {
        &self.game().expect("character in a game").players.shared[self.character(id).data]
    }
    pub(crate) fn shared_data(&mut self, id: InstanceId) -> &mut Blackboard {
        let data = self.character(id).data;
        &mut self.running_game().players.shared[data].board
    }
    pub(crate) fn release_discarded(&mut self, key: &str) -> bool {
        self.mode.clone().release_discard_card(self, key)
    }
    pub(crate) fn times_built(&self, id: InstanceId) -> i32 {
        self.shared(id).build_count
    }
    pub(super) fn skill_count(&self, id: InstanceId) -> i32 {
        self.shared(id).skill_count
    }
    pub(super) fn count_skill(&mut self, id: InstanceId) {
        let data = self.character(id).data;
        self.running_game().players.shared[data].skill_count += 1;
    }
    pub(crate) fn note_death(&mut self, id: InstanceId) {
        let data = self.character(id).data;
        self.running_game().players.shared[data].death_count += 1;
    }
    pub(super) fn source_side(&self, source: Option<InstanceId>) -> Side {
        source.map_or(Side::Default, |id| self.unit(id).player_side)
    }
    /// sortedActivePlayers 26CCB9C. Collect the four possible sides before a reentrant update.
    pub(crate) fn active_sides(&self) -> impl Iterator<Item = Side> + use<> {
        let players = &self.game().expect("game players").players;
        let mut sides = [None; 5];
        for &s in players.by_side.keys() {
            if !self.inactive_players.contains(&s) {
                sides[s as usize] = Some(s);
            }
        }
        sides.into_iter().flatten()
    }
    /// RegisterUnit / UnregisterUnit (2BD4668 / 2BD48BC) read the volume independently.
    pub(in crate::engine) fn change_occupied(&mut self, id: InstanceId, sign: i32) {
        let c = self.character(id);
        // 2B5BF0C / 2B5BF9C: the exemption cannot override prefab or predefined status.
        if c.predefined || c.dont_occupy || self.character_data(id).deployment.occupy == 0 {
            return;
        }
        let (side, volume) = (c.unit.player_side, c.volume);
        self.running_game().player_mut(side).occupied += sign * volume;
    }
    pub(crate) fn remaining(&self, side: Side) -> i32 {
        let p = self.game().unwrap().player(side);
        (p.limit - p.occupied).max(0)
    }
    /// 2734040/4274. A negative balance changes the elapsed time, not the period.
    pub(in crate::engine) fn update_cost(&mut self, side: Side, dt: Fp) {
        let g = self.running_game();
        if g.cost_lock != 0 {
            return;
        }
        let scale = g.players.negative_scale;
        let p = g.player_mut(side);
        if p.cost >= p.max_cost {
            return;
        }
        p.timer.update(if p.cost < 0 { dt * scale } else { dt });
        while self.running_game().player_mut(side).timer.next() {
            let value = self.running_game().player(side).cost;
            self.set_side_cost(side, value + 1);
        }
    }
    pub(crate) fn multiply_cost_period(&mut self, id: InstanceId, factor: f32) -> bool {
        if !self.is_playing() {
            return false;
        }
        let side = self.unit(id).player_side;
        // 2733680 multiplies the shared float option before converting it for this timer.
        let game = self.running_game();
        game.players.cost_period *= factor;
        let period = Fp::from_float(game.players.cost_period);
        game.player_mut(side).timer.keep_progress(period);
        true
    }
    /// The priority queue inserts before equal entries (2731784, 800E938).
    pub(crate) fn modify_cost_timer(
        &mut self,
        id: InstanceId,
        rate: Option<(i32, f32, bool)>,
    ) -> bool {
        // Only the adding asks for it (2733D90), not the removal (2734040).
        if rate.is_some() && !self.is_playing() {
            return false;
        }
        let side = self.unit(id).player_side;
        let source = ObjectPtr::new(self, id);
        let mut rates = std::mem::take(&mut self.running_game().player_mut(side).rates);
        if let Some((priority, factor, locked)) = rate {
            let i = rates.partition_point(|r| r.priority < priority);
            rates.insert(
                i,
                Rate {
                    source,
                    priority,
                    factor,
                    locked,
                },
            );
        } else {
            // 2734190–423C: stale entries stay and a miss does not reset a directly scaled timer.
            let before = rates.len();
            rates.retain(|r| r.source != source || r.source.lock(self).is_none());
            if rates.len() == before {
                self.running_game().player_mut(side).rates = rates;
                return false;
            }
        }
        let g = self.running_game();
        let period = rates
            .iter()
            .fold(g.run.period.as_float(), |p, r| p * r.factor);
        g.players.cost_period = period;
        g.players.no_increase = rates.iter().any(|r| r.locked);
        let p = g.player_mut(side);
        p.timer.keep_progress(Fp::from_float(period));
        p.rates = rates;
        true
    }
}
