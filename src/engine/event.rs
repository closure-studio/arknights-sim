use std::cmp::Reverse;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

use super::tween::Callback;
use super::{BattleController, InstanceId, ObjectPtr};

/// FixedEventHandler.ActionItem: a trigger that a projectile has hit.
#[derive(Clone)]
struct FixedEvent {
    target: ObjectPtr,
    second: u32,
    weight: u32,
    callback: Callback<InstanceId>,
}

/// FixedEventHandler.
#[derive(Clone, Default)]
pub(super) struct FixedEvents {
    batch: Vec<FixedEvent>,
    /// The frame whose coroutine deals a batch right now. A clone taken inside loses the rest of
    /// that batch with the rest of the frame, and its next frame begins a new one.
    dealt_in: Option<u32>,
}

impl BattleController {
    /// BattleController.TrigOrQueueFixedEntityEvent (RVA 0x26D8C34) calls back at once unless
    /// isDeterministic is set (0x26D8DC0). ArkHook Manual sets it and replaces the queue with the
    /// same call (driver.ts:15–46), so the sort keys have no reader.
    pub fn trig_or_queue_fixed_entity_event(
        &mut self,
        target: InstanceId,
        callback: impl FnOnce(&mut BattleController, InstanceId),
    ) {
        callback(self, target);
    }

    /// BattleController.TrigOrQueueFixedPtrEvent (RVA 0x26D8DF4), which ArkHook Manual leaves alone:
    /// FixedEventHandler.QueueEvent (0x6E359E4). The first event of a batch starts an ordinary global
    /// coroutine, whose place among the others is that of any registered then (0x6E35BC8).
    pub fn queue_fixed_ptr_event(
        &mut self,
        target: ObjectPtr,
        second: u32,
        weight: u32,
        callback: impl Fn(&mut BattleController, InstanceId)
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) {
        // What a batch adds to itself is cleared with it, unheard (0x6E35D6C, 0x6E35E4C).
        if self.fixed_events.dealt_in == Some(self.fixed_frame_cnt()) {
            return;
        }
        let first = self.fixed_events.batch.is_empty();
        self.fixed_events.batch.push(FixedEvent {
            target,
            second,
            weight,
            callback: Arc::new(callback),
        });
        if first {
            self.invoke_next_fixed_frame(None, Self::deal_fixed_events);
        }
    }

    /// FixedEventHandler._DealPendingActions (0x6E35C44).
    fn deal_fixed_events(&mut self) {
        self.fixed_events.dealt_in = Some(self.fixed_frame_cnt());
        let mut batch = std::mem::take(&mut self.fixed_events.batch);
        // 0x6E35EAC, whose last key is the place in the batch.
        batch.sort_by_key(|event| {
            let uid = event.target.instance_uid(self);
            (uid, event.second, Reverse(event.weight))
        });
        for event in batch {
            if let Some(target) = event.target.lock(self) {
                (event.callback)(self, target);
            }
        }
        self.fixed_events.dealt_in = None;
    }
}
