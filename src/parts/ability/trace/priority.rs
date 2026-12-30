//! EnemyTraceTargetByPriorityAbility: the priority search and the fallback tile have separate clocks.
use super::*;
use crate::engine::PeriodicTimer;

#[derive(Debug)]
pub(crate) struct Priority {
    pub priority: SelectorId,
    pub fallback: Option<SelectorId>,
    pub key: String,
    pub period: Fp,
    pub default_period: Fp,
    pub targets: bool,
    pub random: Vec2,
    pub forced: bool,
    pub clear_target: bool,
    pub clear_tile: bool,
    pub skip_mark: bool,
    pub drop_unmatched: bool,
}
#[derive(Clone, Copy)]
struct Search {
    period: Fp,
    timer: PeriodicTimer,
    fallback: bool,
}

fn selector(b: &BattleController, a: &AbilityRef, key: SelectorId) -> SelectorRef {
    b.unit(b.ability_owner(a)).selectors[key.0].clone()
}

impl Priority {
    fn first(&self, b: &mut BattleController, a: &AbilityRef) -> Option<InstanceId> {
        b.find_targets(&selector(b, a, self.priority))?
            .first()
            .copied()
    }
    // 30EE66C: only a new attack position needs the singleton selector check.
    fn route(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        if !b.alive(id) {
            return false;
        }
        let owner = b.ability_owner(a);
        if !self.skip_mark
            && attacks(b, a, id)
            && in_reach(b, owner, id)
            && b.root_tile(owner)
                .is_some_and(|g| register_tile(b, a, g, self.random, self.forced))
        {
            let at = cursor(b, a);
            b.cursor_mut(at).marked = true;
            return true;
        }
        b.root_tile(id)
            .is_some_and(|g| register_tile(b, a, g, self.random, self.forced))
    }
    // 30ED744: even a failed refresh of a moved target keeps the current choice for this tick.
    fn keep(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(id) = target(b, a) else { return false };
        if !b.alive(id) || !tile_leads(b, a) {
            return false;
        }
        let at = cursor(b, a);
        if !self.skip_mark && in_reach(b, at.id, id) {
            b.cursor_mut(at).marked = true;
            return true;
        }
        if self
            .first(b, a)
            .map_or(self.drop_unmatched, |first| first != id)
            || b.is_at_exit(at)
        {
            return false;
        }
        if b.root_tile(id) != own(b, a).tile {
            self.route(b, a, id);
        }
        true
    }
}

impl AbilityClass for Priority {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, state: &mut States) {
        state.add(Tracing::new(self.targets, false));
        state.add(Search {
            period: self.period,
            timer: PeriodicTimer::new(self.default_period),
            fallback: false,
        });
    }
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<Search>().period
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    fn trace_cursor(&self, b: &BattleController, a: &AbilityRef) -> Option<bool> {
        Some(own(b, a).tile.is_some())
    }
    fn cast_direct(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        false
    }
    fn cast_on(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        _: Option<InstanceId>,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        false
    }
    // 30EC8C0, 30ECB14: SetData supplies the projected board; Reset only binds the selectors.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        let trace = own_mut(b, a);
        (trace.target, trace.tile) = (None, None);
        let board = b.targeting(a).board;
        let search = b.ability_mut(a).own.get_mut::<Search>();
        if let Some(value) = board.number("cooldown") {
            search.period = Fp::from_float(value);
        }
        let period = board
            .number(&self.key)
            .map(Fp::from_float)
            .unwrap_or(search.timer.period);
        search.timer = PeriodicTimer::new(period);
        for key in std::iter::once(self.priority).chain(self.fallback) {
            b.read_selector_board(&selector(b, a, key), &board);
        }
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.reset(b, a);
        let trace = own_mut(b, a);
        (trace.target, trace.tile) = (None, None);
        let targeting = b.targeting(a);
        for key in std::iter::once(self.priority).chain(self.fallback) {
            b.bind_selector(&selector(b, a, key), &targeting, None);
        }
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        let owner = b.ability_owner(a);
        b.enemy_mut(owner).tracer = Some(a.clone());
        let me = a.clone();
        let listener: Listener = Arc::new(
            move |b: &mut BattleController, (id, _): (Option<InstanceId>, Arg)| {
                if id.is_some() && target(b, &me) == id {
                    own_mut(b, &me).target = None;
                }
            },
        );
        b.events.listen(BattleEvent::UnitFinish, false, &listener);
        own_mut(b, a)
            .listeners
            .push((BattleEvent::UnitFinish, listener));
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        detach_tracer(b, a);
    }
    // 30ED1CC: a valid current target leaves the priority timer ready, not restarted.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let at = cursor(b, a);
        if b.cursor(at).marked || !tile_leads(b, a) {
            b.ability_mut(a).cooldown.make_ready();
            b.ability_mut(a).own.get_mut::<Search>().timer.make_ready();
            if self.clear_target {
                own_mut(b, a).target = None;
            }
            if self.clear_tile {
                own_mut(b, a).tile = None;
                b.ability_mut(a).own.get_mut::<Search>().fallback = false;
            }
        }
        let timer = b.ability(a).cooldown;
        let search = b.ability_mut(a).own.get_mut::<Search>();
        search.timer.update(dt);
        if !timer.period.above(Fp::from(0)) || !timer.ready() {
            return;
        }
        if !search.fallback && has_target(b, a) && self.keep(b, a) {
            return;
        }
        if let Some(id) = self.first(b, a) {
            if self.route(b, a, id) {
                own_mut(b, a).target = Some(ObjectPtr::new(b, id));
                b.ability_mut(a).own.get_mut::<Search>().fallback = false;
            }
        } else if self.drop_unmatched {
            own_mut(b, a).target = None;
        }
        b.ability_mut(a).cooldown.restart();
        let search = b.ability(a).own.get::<Search>();
        if has_target(b, a)
            || search.fallback && search.timer.period.above(Fp::from(0)) && !search.timer.ready()
        {
            return;
        }
        if let Some(key) = self.fallback {
            let at = b.enemy(at.id).map_position();
            if let Some(&g) = b.find_tiles_at(&selector(b, a, key), at).first() {
                register_tile(b, a, g, self.random, self.forced);
                b.ability_mut(a).own.get_mut::<Search>().fallback = true;
            }
        }
        b.ability_mut(a).own.get_mut::<Search>().timer.restart();
    }
}
