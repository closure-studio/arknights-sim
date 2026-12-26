//! ToggleablePassiveBuffAbility. A change to the checker need not change the toggle.
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{BattleController, BuffId, Fp, InstanceId};
use crate::entity::{AbilityRef, Assignment, States};
use crate::parts::checker::Checker;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Toggle {
    pub checker: Arc<dyn Checker>,
    pub inverse: bool,
    pub off_on_detach: bool,
    pub unmanaged: BuffList,
    pub off: BuffList,
}
#[derive(Clone, Default)]
struct Switch {
    on: bool,
    next: Fp,
    off: Vec<BuffId>,
}
fn clear_off(b: &mut BattleController, a: &AbilityRef) {
    for buff in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Switch>().off) {
        b.remove_buff(buff);
    }
}
impl Toggle {
    /// 30A6100: the grant sees the previous deadline, even when forced.
    fn set(&self, b: &mut BattleController, a: &AbilityRef, value: bool, force: bool) {
        let on = value ^ self.inverse;
        let state = b.ability_mut(a).own.get_mut::<Switch>();
        if state.on == on && !force {
            return;
        }
        state.on = on;
        if on {
            b.add_passives(a);
            clear_off(b, a);
        } else {
            b.clear_passives(a);
            if let Some(owner) = b
                .ability(a)
                .owner
                .lock(b)
                .filter(|_| b.ability(a).own.get::<Switch>().off.is_empty())
            {
                for data in self.off.iter() {
                    if let Some(buff) = b.give_ability_buff(a, owner, data) {
                        b.ability_mut(a).own.get_mut::<Switch>().off.push(buff);
                    }
                }
            }
        }
        b.ability_mut(a).own.get_mut::<Switch>().next =
            b.fixed_play_time() + self.checker.restore_delay(b, a);
    }
}
impl AbilityClass for Toggle {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, state: &mut States) {
        state.add(Switch::default());
        self.checker.init(state);
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, id, data);
        self.checker.load(b, a);
    }
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        b.ability_mut(a).own.get_mut::<Switch>().on = false;
        Passive.attach(b, a, id, dummy);
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        self.checker.attached(b, a);
        let initial = self.checker.initial(b, a);
        let now = b.fixed_play_time();
        b.ability_mut(a).own.get_mut::<Switch>().next = if initial {
            now
        } else {
            now + self.checker.restore_delay(b, a)
        };
        self.set(b, a, initial, true);
    }
    fn add_passives(&self, b: &mut BattleController, a: &AbilityRef) {
        let state = b.ability(a).own.get::<Switch>();
        if !state.on || b.fixed_play_time() < state.next {
            return;
        }
        Passive.add_passives(b, a);
        let owner = b.ability_owner(a);
        for data in self.unmanaged.iter() {
            b.give_ability_buff(a, owner, data);
        }
    }
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        if let Some(on) = self.checker.tick(b, a, dt) {
            self.set(b, a, on, false);
        }
    }
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        clear_off(b, a);
        Passive.detach(b, a);
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        if self.off_on_detach {
            self.set(b, a, false, false);
        }
        self.checker.detached(b, a);
    }
}
