//! What a modifier goes through: ApplyModifier 27A9F3C, SetHpInternal 27BD378 and the services that make it.
use super::buff_tests::{buff, flagged, run_for, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::masked;
use super::modifier::HpSwitches;
use super::node_tests::{
    Act, act, always_next, area, consume, cost, damage, give, named, new, run_as,
};
use super::push_tests::held;
use super::talent_tests::{keyed, neighbours, passive};
use super::*;
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::modifier::{CancelReason, Modifier, TargetType};
use crate::engine::{Arg, Attribute, Flag, Listener, ObjectPtr, Operation, UnitEvent};
use crate::entity::{AbilityBuff, DamageType, Masks, Recovery};
use serde_json::json;
use std::panic::AssertUnwindSafe;
use std::sync::Mutex;

struct Does<F>(AssertUnwindSafe<F>);

impl<F> std::fmt::Debug for Does<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Does")
    }
}

impl<F: Fn(&mut BattleController, &mut Snapshot) + Send + Sync> ActionNode for Does<F> {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        (self.0)(battle, snapshot);
        true
    }
}

pub(super) fn does(
    b: &mut BattleController,
    id: InstanceId,
    event: BuffEvent,
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> u32 {
    b.put(id, None, doing(event, act))
}

pub(super) fn acts(
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> ActionList {
    ActionList::new(vec![Box::new(Does(AssertUnwindSafe(act)))])
}

pub(super) fn doing(
    event: BuffEvent,
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> AbilityBuff {
    let mut own = passive("does", BuffEvent::BuffStart, vec![]);
    own.edit().template = named(Arc::new([(event, acts(act))].into()));
    own.edit().alone = true;
    own
}

pub(super) fn brought(
    b: &mut BattleController,
    id: InstanceId,
    events: &[UnitEvent],
) -> Arc<Mutex<Vec<Arg>>> {
    let all = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&all);
    let hears: Listener = Arc::new(move |_, (_, given)| own.lock().unwrap().push(given));
    for &event in events {
        b.unit_mut(id).events.listen(event, false, &hears);
    }
    all
}

#[derive(Clone, Debug, Default)]
pub(super) struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    pub(super) fn say(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }
    pub(super) fn take(&self) -> String {
        std::mem::take(&mut *self.0.lock().unwrap()).join(" ")
    }
}

type Edit = fn(&str, &mut BattleController, &mut Modifier, [InstanceId; 3]);

struct Mode(Log, Edit, [InstanceId; 3]);

impl GameMode for Mode {
    fn on_finalize_entity_damage(
        &self,
        battle: &mut BattleController,
        unit: InstanceId,
        modifier: &mut Modifier,
    ) {
        assert_eq!(unit, self.2[0]);
        self.0.say("finalize".into());
        (self.1)("finalize", battle, modifier, self.2);
    }
    fn on_entity_apply_modifier(
        &self,
        battle: &mut BattleController,
        unit: InstanceId,
        modifier: &mut Modifier,
    ) -> bool {
        assert_eq!(unit, self.2[0]);
        self.0.say("apply".into());
        (self.1)("apply", battle, modifier, self.2);
        modifier.value() != Fp::from(13)
    }
}

fn told(edit: Edit) -> (BattleController, [InstanceId; 3], Log) {
    let (mut b, target, source) = neighbours();
    let ids = [target, source, b.enemies().next().unwrap().0];
    let log = Log::default();
    b.unit_mut(target).hp = Fp::from(500);
    b.unit_mut(target).start_sp(&Recovery {
        cost: 9,
        charges: 1,
        initial: 0,
        kinds: 4,
        increments: [Fp::from(1); 4],
        recovers_during_effect: false,
    });
    use BuffEvent::*;
    for (who, id) in ["T", "S", "O"].into_iter().zip(ids) {
        for event in [
            BeforeApplyingModifier,
            ApplyingModifier,
            AppliedModifier,
            OutputModifier,
            TakeDamage,
            OutputDamage,
            AfterOutputDamage,
            BeforeTrySetHpZero,
            ApplyingSkippedModifier,
            BeforeTargetApplyModifier,
            AfterOutputHeal,
        ] {
            let (log, name) = (log.clone(), format!("{who}{}", event as u32));
            does(&mut b, id, event, move |b, snapshot| {
                log.say(name.clone());
                edit(&name, b, &mut snapshot.modifier, ids);
            });
        }
        let hears = |name: String| -> Listener {
            let log = log.clone();
            Arc::new(move |_, _| log.say(name.clone()))
        };
        for (event, name) in [
            (UnitEvent::BeforeApplyingModifier, "5"),
            (UnitEvent::ApplyingModifier, "6"),
            (UnitEvent::AppliedModifier, "7"),
            (UnitEvent::OutputModifier, "8"),
            (UnitEvent::TakeDamage, "10"),
            (UnitEvent::OutputDamage, "11"),
            (UnitEvent::TakeHeal, "heal"),
        ] {
            let pool = &mut b.unit_mut(id).events;
            pool.listen(event, false, &hears(format!("e{who}{name}")));
        }
    }
    for (event, name) in [
        (BattleEvent::BeforeApplyingModifier, "g5"),
        (BattleEvent::ApplyingModifier, "g6"),
        (BattleEvent::AppliedModifier, "g7"),
    ] {
        let log = log.clone();
        let listener: Listener = Arc::new(move |_, _| log.say(name.into()));
        b.events.listen(event, false, &listener);
    }
    b.mode = Arc::new(Mode(log.clone(), edit, ids));
    (b, ids, log)
}

fn eight(b: &BattleController, source: Option<InstanceId>, target: InstanceId) -> Modifier {
    let mut hit = damage(b, source, target, DamageType::Physical);
    hit.set_value(Fp::from(8));
    hit
}

fn rows(b: &mut BattleController, run: impl FnOnce(&mut BattleController)) -> Vec<(i64, i64)> {
    let from = b.trace().unwrap().len();
    run(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|row| match row.event {
        Event::Modify {
            target_type,
            amount,
            real,
            applied,
            reason,
            ..
        } => Some([
            (target_type == 0).then_some((amount, real)),
            (applied == 0).then_some((-1, i64::from(reason))),
        ]),
        _ => None,
    });
    rows.flatten().flatten().collect()
}

const WHOLE: &str = "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply T7 eT7 g7 S21";

fn spot_strikes(
    b: &mut BattleController,
    spot: InstanceId,
    target: InstanceId,
    rate: i32,
) -> CancelReason {
    let attack = b.unit(spot).modes[0].attack.clone().unwrap();
    b.interrupt_ability(&attack);
    b.reset_cooldown(&attack, false);
    b.overwrite_raw(spot, Attribute::HitratePhysical, Fp::from(rate), true);
    let taken = brought(b, target, &[UnitEvent::TakeDamage]);
    assert!(b.cast_on(&attack, Some(target), None, true));
    assert!(b.spell(&attack));
    let Some(Arg::Modifier(hit)) = taken.lock().unwrap().pop() else {
        panic!("expected a melee hit");
    };
    hit.cancel_reason()
}

fn block() -> Act {
    let fields = json!({
        "_filterDamageType": false,
        "_damageMask": "NONE",
        "_useDynamicVar": false,
        "_allowNegativeDynamicVar": false,
        "_useFixedValue": false,
        "_showDamageNumber": false,
        "_specifyBlockEffect": null,
        "_useSource": false,
        "_sourceType": "SOURCE",
        "_filterApplyWay": false,
        "_applyWayFilter": "NONE",
        "_showShieldUI": true,
    });
    act("BlockDamage", fields)
}
