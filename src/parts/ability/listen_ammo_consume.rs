//! ListenAmmoConsumeAbility (cs 645317): gives buffs to its owner and to whoever has used up ammunition.
use super::passive::Passive;
use super::read::{Class, Row};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, Blackboard, BlackboardValue::Number, BuffId,
    InstanceId as Id, Listener, Validator,
};
use crate::entity::{AbilityPtr, AbilityRef, States};
use crate::read::Result;
use std::sync::Arc;

#[derive(Debug, Clone)]
struct Consumed {
    check: Option<Validator>,
    to_owner: BuffList,
    to_consumer: BuffList,
    count: String,
}
/// m_ownerBuffs and its subscription. DoDetach ends both.
#[derive(Clone, Default)]
struct Heard {
    given: Vec<BuffId>,
    listener: Option<Listener>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    super::read::passive(r)?;
    Ok(Arc::new(Consumed {
        check: r.validator("_targetValidator")?,
        to_owner: r.buffs("_buffsToOwner")?,
        to_consumer: r.buffs("_buffsToConsumer")?,
        count: r.word("_keyToStoreAmmoConsumeCnt")?.unwrap_or_default(),
    }))
}

impl Consumed {
    fn give(&self, b: &mut B, a: &AbilityRef, buffs: &BuffList, to: Id, used: i32) -> Vec<BuffId> {
        let mut extra = Blackboard::default();
        if !self.count.is_empty() {
            extra.put(&self.count, Number(used as f32));
        }
        let extra = b.boards.insert(extra);
        let own = b.ability(a);
        let (owner, board) = (own.owner.lock(b), own.board.clone());
        let by = AbilityPtr::new(b, a);
        let mut given = Vec::new();
        for data in buffs.iter() {
            given.extend(b.new_buff_from_boards(to, owner, data, &board, Some(&extra), Some(&by)));
        }
        given
    }
    /// _OnConsumeAmmo 3094298.
    fn consumed(&self, b: &mut B, a: &AbilityRef, consumer: Option<Id>, used: i32) {
        if let Some(check) = &self.check {
            // 3094400, 3094444
            if !consumer.is_some_and(|id| b.validator_takes(check, a, id, false)) {
                return;
            }
        }
        // 3094488
        if let Some(owner) = b.ability(a).owner.lock(b) {
            let given = self.give(b, a, &self.to_owner, owner, used);
            b.ability_mut(a).own.get_mut::<Heard>().given.extend(given);
        }
        // 309456C, 30945D4: the first buffs may have removed it.
        if let Some(id) = consumer.filter(|&id| b.any_unit(id).is_some()) {
            self.give(b, a, &self.to_consumer, id, used);
        }
    }
}

impl AbilityClass for Consumed {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Heard::default());
    }
    /// DoAttach 3093FB8.
    fn attach(&self, b: &mut B, a: &AbilityRef, id: Id, dummy: bool) {
        Passive.attach(b, a, id, dummy);
        if let Some(check) = &self.check {
            b.set_validator(a, check);
        }
        let (class, me) = (self.clone(), a.clone());
        let listener: Listener = Arc::new(move |b, (id, arg)| {
            if let Arg::Ammo(used) = arg {
                class.consumed(b, &me, id, used);
            }
        });
        b.events.listen(BattleEvent::AmmoConsume, false, &listener);
        b.ability_mut(a).own.get_mut::<Heard>().listener = Some(listener);
    }
    /// DoDetach 3094168: its buffs go before anything else.
    fn detach(&self, b: &mut B, a: &AbilityRef) {
        let heard = std::mem::take(b.ability_mut(a).own.get_mut::<Heard>());
        for buff in heard.given {
            b.remove_buff(buff);
        }
        if let Some(listener) = heard.listener {
            b.events.forget(BattleEvent::AmmoConsume, &listener);
        }
        Passive.detach(b, a);
    }
}
