//! GroupedMovement 2EE1648, driven by MovementSwitchControllerBasedOnTime 2EE69B4 or by [`Aglna2`].
use super::*;
use crate::engine::PeriodicTimer;

#[derive(Debug)]
pub(crate) struct Group {
    pub children: Vec<Arc<dyn ProjectilePart>>,
    pub periods: Vec<f32>,
    pub keys: Vec<String>,
    pub abilities: Vec<String>,
    pub near: Option<f32>,
    pub inherit: bool,
}

#[derive(Clone, Default)]
struct Switch {
    index: usize,
    saved: Vec<States>,
    periods: Vec<Fp>,
    timer: Option<PeriodicTimer>,
    jumped: bool,
    seeking: oblvns::Control,
    control: aglna2::Control,
    wolf: whitw2::Control,
}

impl Switch {
    // 2EE7228: no carry on switching, and no timer beyond the last slot.
    fn restart(&mut self) {
        self.timer = self.periods.get(self.index).and_then(|&period| {
            period.above(Fp::from(0)).then(|| {
                let mut timer = PeriodicTimer::new(period);
                timer.restart();
                timer
            })
        });
    }
}

impl Group {
    pub(super) fn seeking(b: &mut BattleController, me: PartRef) -> &mut oblvns::Control {
        &mut b.shot_part_mut::<Switch>(me).seeking
    }
    pub(super) fn control(b: &mut BattleController, me: PartRef) -> &mut aglna2::Control {
        &mut b.shot_part_mut::<Switch>(me).control
    }
    pub(super) fn wolf(b: &mut BattleController, me: PartRef) -> &mut whitw2::Control {
        &mut b.shot_part_mut::<Switch>(me).wolf
    }
    pub(super) fn timer(b: &mut BattleController, me: PartRef) -> Option<&mut PeriodicTimer> {
        b.shot_part_mut::<Switch>(me).timer.as_mut()
    }
    pub(super) fn index(b: &BattleController, me: PartRef) -> usize {
        b.shot_part::<Switch>(me).index
    }
    // Only the active child occupies the part slot, so a nested stop sees that same child.
    pub(super) fn select(&self, b: &mut BattleController, me: PartRef, index: usize) {
        let own = &mut b.shot_mut(me.projectile).parts[me.index].own;
        let switch = own.get_mut::<Switch>();
        let last = self.children.len() - 1;
        let previous = switch.index.min(last);
        switch.index = index;
        let next = index.min(last);
        if next != previous {
            let mut state = std::mem::take(switch);
            std::mem::swap(own, &mut state.saved[previous]);
            std::mem::swap(own, &mut state.saved[next]);
            *own.get_mut() = state;
        }
    }
    pub(super) fn current(&self, b: &BattleController, me: PartRef) -> &dyn ProjectilePart {
        let index = b.shot_part::<Switch>(me).index;
        &*self.children[index.min(self.children.len() - 1)]
    }
    // 2EE3E24 / 29DDE20: the first entity, not its hit mount.
    fn retarget(&self, b: &mut BattleController, me: PartRef, index: usize) {
        let Some(name) = self.abilities.get(index).filter(|s| !s.is_empty()) else {
            return;
        };
        let Some(source) = b.shot_source(me.projectile).filter(|&s| b.alive(s)) else {
            return;
        };
        let Some(target) = b
            .named_ability(source, name)
            .and_then(|a| b.ability_selector(&a))
            .and_then(|s| b.find_targets(&s))
            .and_then(|targets| targets.first().copied())
        else {
            return;
        };
        let aim = Aim::Unit(ObjectPtr::new(b, target));
        b.trace_target(me.projectile, &aim);
        Self::aim(b, me, aim);
    }
    /// SwitchTraceTarget 2EE1E54, 29DDE20: only of the active child.
    pub(super) fn aim(b: &mut BattleController, me: PartRef, aim: Aim) {
        let at = b.aim_point(&aim).ok().flatten();
        let motion = b.shot_part_mut::<Motion>(me);
        motion.mount = Some(aim);
        motion.target = at.unwrap_or(motion.target);
    }
    /// SwitchMovementIndex 2EE42A0.
    pub(super) fn switch(
        &self,
        b: &mut BattleController,
        me: PartRef,
        index: usize,
        inherit: bool,
    ) {
        let direction = b.shot_part::<Motion>(me).direction;
        self.select(b, me, index);
        if inherit {
            b.shot_part_mut::<Motion>(me).direction = direction;
        }
        angle::switched(b, me);
    }
    // 2EE6E74: near wins over a timer expiring in the same frame.
    fn update(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let state = b.shot_part::<Switch>(me);
        let near = self.near.filter(|_| !state.jumped).is_some_and(|distance| {
            let motion = b.shot_part::<Motion>(me);
            let Ok(now) = b.aim_point(&motion.mount.unwrap_or(Aim::None)) else {
                return false;
            };
            let [x, y, _] =
                difference(now.unwrap_or(motion.target), b.shot(me.projectile).position);
            x * x + y * y <= distance * distance
        });
        let state = b.shot_part_mut::<Switch>(me);
        let index = if near {
            state.jumped = true;
            self.children.len() - 1
        } else {
            let Some(timer) = &mut state.timer else {
                return;
            };
            timer.update(dt);
            if !timer.ready() {
                return;
            }
            state.index + 1
        };
        self.switch(b, me, index, self.inherit);
        b.shot_part_mut::<Switch>(me).restart();
        self.retarget(b, me, index);
    }
}

impl ProjectilePart for Group {
    fn init_state(&self, own: &mut States) {
        let mut saved = Vec::new();
        for child in &self.children {
            let mut slot = States::default();
            child.init_state(&mut slot);
            slot.add(Switch::default());
            saved.push(slot);
        }
        *own = std::mem::take(&mut saved[0]);
        own.get_mut::<Switch>().saved = saved;
    }
    fn adjustable(&self) -> Option<bool> {
        Some(self.children.iter().all(|c| c.adjustable() == Some(true)))
    }
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        // 29EE4DC: the launch UID belongs to the first child. The group initializes last.
        for (i, child) in self.children.iter().enumerate() {
            self.select(b, me, i);
            child.init(b, me, start, target);
            b.shot_mut(me.projectile).parts[me.index].uid = b.next_unique_id();
        }
        self.select(b, me, 0);
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let periods = if self.keys.is_empty() {
            self.periods.iter().copied().map(Fp::from_float).collect()
        } else {
            self.keys
                .iter()
                .map(|k| Fp::from_float(board.number(k).unwrap_or_default()))
                .collect()
        };
        let state = b.shot_part_mut::<Switch>(me);
        state.periods = periods;
        state.jumped = false;
        state.restart();
    }
    fn born(&self, b: &mut BattleController, me: PartRef) {
        let now = Self::index(b, me);
        for (i, child) in self.children.iter().enumerate() {
            self.select(b, me, i);
            child.born(b, me);
        }
        self.select(b, me, now);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.update(b, me, dt);
        self.current(b, me).tick(b, me, dt);
    }
    fn hit(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        self.current(b, me).hit(b, me, target);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        // 2EE2078: no group DealReached (2EE1B68); clear scales before the child's stop.
        b.shot_mut(me.projectile).scales.clear();
        self.current(b, me).stopped(b, me);
    }
}
