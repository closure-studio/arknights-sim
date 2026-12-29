//! ToggleablePassiveBuffAbility and what is built on it: ToggleableOnlyOncePassiveBuffAbility,
//! ToggleablePassiveAbilityGroup and ToggleablePassiveWrapperAbility. A change to the checker need not change the
//! toggle.
use super::group::children;
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{BattleController, BuffId, Fp, InstanceId};
use crate::entity::{AbilityRef, Assignment, States};
use crate::parts::checker::Checker;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct Toggle {
    pub checker: Arc<dyn Checker>,
    pub inverse: bool,
    pub off_on_detach: bool,
    pub unmanaged: BuffList,
    pub off: BuffList,
}
#[derive(Clone)]
struct Switch {
    rules: Arc<Toggle>,
    on: bool,
    next: Fp,
    off: Vec<BuffId>,
}
/// How far the only turn of a ToggleableOnlyOncePassiveBuffAbility has come.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    Waiting,
    On,
    Over,
}
/// That a toggle also turns its children, and whether it has buffs of its own.
#[derive(Clone)]
struct Grouped {
    buffs: bool,
}
fn clear_off(b: &mut BattleController, a: &AbilityRef) {
    for buff in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Switch>().off) {
        b.remove_buff(buff);
    }
}
/// get_toggled 30A6014
pub(crate) fn toggled(b: &BattleController, a: &AbilityRef) -> bool {
    b.ability(a).own.get::<Switch>().on
}
/// Whether the time to turn on again has come.
pub(crate) fn due(b: &BattleController, a: &AbilityRef) -> bool {
    b.fixed_play_time() >= b.ability(a).own.get::<Switch>().next
}
/// Checker.SetToggledInternal 309B1B0; when nothing changes, UpdateNextActiveTime 30A6FA0.
pub(crate) fn turn(b: &mut BattleController, a: &AbilityRef, value: bool) {
    if !set(b, a, value, false) {
        postpone(b, a);
    }
}
fn postpone(b: &mut BattleController, a: &AbilityRef) {
    let checker = b.ability(a).own.get::<Switch>().rules.checker.clone();
    let next = b.fixed_play_time() + checker.restore_delay(b, a);
    b.ability_mut(a).own.get_mut::<Switch>().next = next;
}
/// 30A6100: the grant sees the previous deadline, even when forced. Whether it has changed anything.
pub(crate) fn set(b: &mut BattleController, a: &AbilityRef, value: bool, force: bool) -> bool {
    let state = b.ability_mut(a).own.get_mut::<Switch>();
    let on = value ^ state.rules.inverse;
    if state.on == on && !force {
        return false;
    }
    state.on = on;
    let own = &b.ability(a).own;
    match (own.find::<Turn>().copied(), own.find::<Grouped>().cloned()) {
        (Some(turn), _) => change_once(b, a, on, turn),
        (_, Some(group)) => {
            // 30A72D8, unlike 30A5E28, begins with what a ToggleablePassiveBuffAbility does.
            if group.buffs {
                change(b, a, on);
            }
            change_children(b, a, on);
        }
        _ => change(b, a, on),
    }
    postpone(b, a);
    true
}
/// OnToggleChanged 30A5BC0
fn change(b: &mut BattleController, a: &AbilityRef, on: bool) {
    if on {
        b.add_passives(a);
        clear_off(b, a);
        return;
    }
    b.clear_passives(a);
    let state = b.ability(a).own.get::<Switch>();
    let (rules, given) = (state.rules.clone(), !state.off.is_empty());
    let Some(owner) = b.ability(a).owner.lock(b).filter(|_| !given) else {
        return;
    };
    for data in rules.off.iter() {
        if let Some(buff) = b.give_ability_buff(a, owner, data) {
            b.ability_mut(a).own.get_mut::<Switch>().off.push(buff);
        }
    }
}
/// OnToggleChanged 30A58FC. The buffs for its off state are never given.
fn change_once(b: &mut BattleController, a: &AbilityRef, on: bool, turn: Turn) {
    let next = match (turn, on) {
        (Turn::Waiting, true) => {
            b.add_passives(a);
            Turn::On
        }
        (Turn::On, false) => {
            b.clear_passives(a);
            Turn::Over
        }
        _ => return,
    };
    *b.ability_mut(a).own.get_mut() = next;
}
/// OnToggleChanged 30A5E28 and 30A72D8, in the same order for both.
fn change_children(b: &mut BattleController, a: &AbilityRef, on: bool) {
    for child in children(b, a) {
        if !on {
            b.detach_ability(&child);
        } else if let Some(owner) = b.ability(a).owner.lock(b) {
            b.attach_ability(&child, owner, false);
        }
    }
}
impl AbilityClass for Toggle {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    /// Its selector is that of the checker, for which alone it searches.
    fn targets_tiles(&self) -> bool {
        self.checker.finds_tiles()
    }
    fn init_state(&self, state: &mut States) {
        state.add(Switch {
            rules: Arc::new(self.clone()),
            on: false,
            next: Fp::default(),
            off: Vec::new(),
        });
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
        set(b, a, initial, true);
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
            set(b, a, on, false);
        }
    }
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        clear_off(b, a);
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        if self.off_on_detach {
            set(b, a, false, true);
        }
        self.checker.detached(b, a);
    }
}

/// ToggleableOnlyOncePassiveBuffAbility
#[derive(Debug)]
pub(crate) struct Once(pub Toggle);
impl AbilityClass for Once {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, state: &mut States) {
        self.0.init_state(state);
        state.add(Turn::Waiting);
    }
    /// 30A5784
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.0.set_data(b, a, id, data);
        *b.ability_mut(a).own.get_mut() = Turn::Waiting;
    }
}

/// ToggleablePassiveAbilityGroup. Unless `_setToggleFalseOnDetached` is set, its children outlast it.
#[derive(Debug)]
pub(crate) struct Group(pub Toggle);
impl AbilityClass for Group {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, state: &mut States) {
        self.0.init_state(state);
        state.add(Grouped { buffs: false });
    }
    /// 30A5C8C
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.0.set_data(b, a, id, data);
        for (i, child) in children(b, a).iter().enumerate() {
            let signal = format!("{}.{}", data.signal.as_deref().unwrap_or(""), i + 1);
            let data = Assignment {
                signal: Some(signal.into()),
                ..data.clone()
            };
            b.give_ability(child, id, &data);
        }
    }
}

/// ToggleablePassiveWrapperAbility: buffs of its own, and children that have the very data that it has.
#[derive(Debug)]
pub(crate) struct Wrapper(pub Toggle);
impl AbilityClass for Wrapper {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, state: &mut States) {
        self.0.init_state(state);
        state.add(Grouped { buffs: true });
    }
    /// 30A71B4
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.0.set_data(b, a, id, data);
        for child in children(b, a) {
            b.give_ability(&child, id, data);
        }
    }
}
