//! BldskTalent_1: whoever dies in the range of its owner, among those that its options take, gives a buff to the
//! owner and one to somebody else in the range.
use super::passive::Passive;
use crate::engine::ability::AbilityClass;
use crate::engine::action::ActionList;
use crate::engine::{
    BattleController, BattleEvent, InstanceId, Listener, ObjectPtr, OptionsData, TargetOptions,
};
use crate::entity::{AbilityRef, BuffData, States};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct Fallen {
    pub options: Arc<OptionsData>,
    pub actions: ActionList,
    pub own: Arc<BuffData>,
    pub ally: Arc<BuffData>,
}
#[derive(Clone, Default)]
struct Watch {
    options: Option<TargetOptions>,
    listener: Option<Listener>,
}
impl AbilityClass for Fallen {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Watch::default());
    }
    /// 30BCE60
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        Passive.attach(b, a, id, dummy);
        let options = TargetOptions::bind(self.options.clone(), b, id);
        b.ability_mut(a).own.get_mut::<Watch>().options = Some(options);
    }
    /// 30BCF00
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        let (class, me) = (self.clone(), a.clone());
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            if let Some(unit) = unit {
                class.unit_finish(b, &me, unit);
            }
        });
        b.events.listen(BattleEvent::UnitFinish, false, &listener);
        b.ability_mut(a).own.get_mut::<Watch>().listener = Some(listener);
    }
    /// 30BD014
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        if let Some(listener) = b.ability_mut(a).own.get_mut::<Watch>().listener.take() {
            b.events.forget(BattleEvent::UnitFinish, &listener);
        }
    }
}
impl Fallen {
    /// 30BD714
    fn unit_finish(&self, b: &mut BattleController, a: &AbilityRef, unit: InstanceId) {
        let reason = b.unit(unit).finish_reason;
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        let options = &b.ability(a).own.get::<Watch>().options;
        if reason.is_some_and(|reason| reason.is_death())
            && options.as_ref().is_some_and(|own| own.verify(b, unit))
            && b.selector_holds(&selector, unit)
        {
            self.trigger(b, a, unit);
        }
    }
    /// 30BD128
    fn trigger(&self, b: &mut BattleController, a: &AbilityRef, unit: InstanceId) {
        let (owner, target) = (b.ability(a).owner, ObjectPtr::new(b, unit));
        b.within(
            |top| {
                top.ability = Some(a.clone());
                top.target = Some(target);
                top.source = Some(owner);
            },
            |b| b.run_ability_actions(a, &self.actions),
        );
        let id = b.ability_owner(a);
        b.give_ability_buff(a, id, &self.own);
        let found = b.ability_selector(a).and_then(|s| b.find_targets(&s));
        let mut others = found.unwrap_or_default();
        // List.Remove takes the first one only.
        if let Some(at) = others.iter().position(|&other| other == id) {
            others.remove(at);
        }
        // 30BD3F8 skips Uniform itself, including its empty-range trace.
        if others.is_empty() {
            return;
        }
        if let Some(&ally) = b.random_imp().uniform(&others) {
            b.give_ability_buff(a, ally, &self.ally);
        }
    }
}
