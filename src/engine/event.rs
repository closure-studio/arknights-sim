use super::{BattleController, InstanceId};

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
}
