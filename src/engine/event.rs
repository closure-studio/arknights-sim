use std::cmp::Reverse;
use std::mem;
use std::panic::{RefUnwindSafe, UnwindSafe};

use super::coroutine::Stored;
use super::{BattleController, InstanceId, ObjectPtr};

trait Callback: FnOnce(&mut BattleController, InstanceId) + Stored {
    fn clone_box(&self) -> Box<dyn Callback>;
}

impl<F: FnOnce(&mut BattleController, InstanceId) + Clone + Stored> Callback for F {
    fn clone_box(&self) -> Box<dyn Callback> {
        Box::new(self.clone())
    }
}

impl Clone for Box<dyn Callback> {
    fn clone(&self) -> Self {
        (**self).clone_box()
    }
}

#[derive(Clone)]
struct PendingEvent {
    target: ObjectPtr,
    secondary_comp_uid: u32,
    third_compare_weight: u32,
    seq_num: i32,
    callback: Option<Box<dyn Callback>>,
}

impl PendingEvent {
    /// FixedEventHandler._CompareEvent (RVA 0x6E35EAC) compares unsigned weights in descending order.
    fn sort_key(&self, battle: &BattleController) -> (u32, u32, Reverse<u32>, i32) {
        (
            self.target.instance_uid(battle),
            self.secondary_comp_uid,
            Reverse(self.third_compare_weight),
            self.seq_num,
        )
    }
}

// shortcut: no dispatcher ID, retain it when explicit FixedEventHandler.Clear is modeled.
#[derive(Default)]
pub(super) struct FixedEventHandler {
    pending_actions: Vec<PendingEvent>,
    dispatching: bool,
}

impl Clone for FixedEventHandler {
    fn clone(&self) -> Self {
        // A running dispatcher has no resumable stack in the clone to clear this batch.
        if self.dispatching {
            return Self::default();
        }
        Self {
            pending_actions: self.pending_actions.clone(),
            dispatching: false,
        }
    }
}

impl BattleController {
    /// BattleController.TrigOrQueueFixedEntityEvent (RVA 0x26D8C34) is replaced by ArkHook Manual (driver.ts:15–46).
    pub fn trig_or_queue_fixed_entity_event(
        &mut self,
        target: InstanceId,
        callback: impl FnOnce(&mut BattleController, InstanceId),
    ) {
        callback(self, target);
    }

    /// BattleController.TrigOrQueueFixedPtrEvent (RVA 0x26D8DF4) → FixedEventHandler.QueueEvent (RVA 0x6E359E4).
    pub fn trig_or_queue_fixed_ptr_event(
        &mut self,
        target: InstanceId,
        secondary_comp_uid: u32,
        third_compare_weight: u32,
        callback: impl FnOnce(&mut BattleController, InstanceId)
        + Clone
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) {
        let target = ObjectPtr::new(self, target);
        let pending = &mut self.fixed_event_handler.pending_actions;
        let seq_num = i32::try_from(pending.len()).expect("fixed event seq_num must fit in i32");
        pending.push(PendingEvent {
            target,
            secondary_comp_uid,
            third_compare_weight,
            seq_num,
            callback: Some(Box::new(callback)),
        });
        if pending.len() == 1 {
            self.invoke_next_fixed_frame(None, Self::deal_pending_actions);
        }
    }

    /// FixedEventHandler._DealPendingActions (RVA 0x6E35C44) fixes the count after sorting, not at snapshot time.
    fn deal_pending_actions(&mut self) {
        if self.fixed_event_handler.pending_actions.len() >= 2 {
            let mut pending = mem::take(&mut self.fixed_event_handler.pending_actions);
            pending.sort_unstable_by_key(|event| event.sort_key(self));
            self.fixed_event_handler.pending_actions = pending;
        }

        self.fixed_event_handler.dispatching = true;
        let n = self.fixed_event_handler.pending_actions.len();
        for index in 0..n {
            let event = &mut self.fixed_event_handler.pending_actions[index];
            let target = event.target;
            let callback = event.callback.take().unwrap();
            if let Some(id) = target.lock(self) {
                callback(self, id);
            }
        }
        // Appends during callbacks join the nonempty list but fall outside the fixed bound.
        self.fixed_event_handler.pending_actions.clear();
        self.fixed_event_handler.dispatching = false;
    }
}
