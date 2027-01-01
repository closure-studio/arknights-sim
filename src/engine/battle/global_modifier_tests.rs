//! The modifiers that belong to no unit: _ApplyGlobalModifier 26CEF0C and _DoApplyGlobalModifier 26ED144.
use super::modifier_tests::{Log, does};
use super::node_tests::{Act, act, run};
use super::side_tests::advance_until;
use super::skill_tests::{alone, only, run_to};
use super::talent_tests::neighbours;
use super::*;
use crate::engine::{Arg, CancelReason, Listener, Modifier, ObjectPtr, TargetType, UnitEvent};
use serde_json::{Value, json};

type Edit = fn(&str, &mut BattleController, &mut Modifier, [InstanceId; 2]);

struct Mode {
    log: Log,
    edit: Edit,
    ids: [InstanceId; 2],
    ends: bool,
}

impl GameMode for Mode {
    fn on_applying_global_modifier(&self, battle: &mut BattleController, modifier: &mut Modifier) {
        self.log.say("mode".into());
        (self.edit)("mode", battle, modifier, self.ids);
    }
    fn on_player_life_to_zero(&self, battle: &mut BattleController, side: PlayerSide) {
        self.log.say("zero".into());
        if self.ends {
            DefaultGameMode.on_player_life_to_zero(battle, side);
        }
    }
}

fn told(edit: Edit, ends: bool) -> (BattleController, [InstanceId; 2], Log) {
    let (mut b, first, second) = neighbours();
    let (ids, log) = ([first, second], Log::default());
    for (who, id) in ["A", "B"].into_iter().zip(ids) {
        for event in [
            BuffEvent::BeforeApplyingModifier,
            BuffEvent::ApplyingModifier,
            BuffEvent::OutputModifier,
            BuffEvent::BeforeTargetApplyModifier,
            BuffEvent::AppliedModifier,
        ] {
            let (log, name) = (log.clone(), format!("{who}{}", event as u32));
            does(&mut b, id, event, move |b, snapshot| {
                log.say(name.clone());
                edit(&name, b, &mut snapshot.modifier, ids);
            });
        }
        for (event, name) in [
            (UnitEvent::OutputModifier, "8"),
            (UnitEvent::AppliedModifier, "7"),
        ] {
            let (log, name) = (log.clone(), format!("e{who}{name}"));
            let hears: Listener = Arc::new(move |_, (unit, _)| {
                assert_eq!(unit, Some(id));
                log.say(name.clone());
            });
            b.unit_mut(id).events.listen(event, false, &hears);
        }
    }
    let applied = log.clone();
    let applied: Listener = Arc::new(move |_, _| applied.say("g7".into()));
    b.events
        .listen(BattleEvent::AppliedModifier, false, &applied);
    let changed = log.clone();
    let changed: Listener = Arc::new(move |_, (_, given)| {
        let Arg::LifeDelta(delta) = given else {
            panic!("a life delta");
        };
        changed.say(format!("life{}", delta.as_int()));
    });
    b.events
        .listen(BattleEvent::LifePointChanged, false, &changed);
    b.mode = Arc::new(Mode {
        log: log.clone(),
        edit,
        ids,
        ends,
    });
    (b, ids, log)
}

fn node(class: &str, fields: Value, key: &str, value: f32) -> Act {
    act(class, fields).with(key, value)
}

fn limit(value: f32, minus: bool) -> Act {
    let fields = json!({
        "_sourceType": "BUFF_OWNER",
        "_blackboardKey": "value_char",
        "_isMins": minus,
        "_getPlayerSideSource": false,
    });
    node("ModifyCharacterLimit", fields, "value_char", value)
}

fn max_cost(value: f32, minus: bool, ensures: bool) -> Act {
    let fields = json!({
        "_sourceType": "SOURCE",
        "_isMinus": minus,
        "_ensureCurCostNotExceedMax": ensures,
    });
    node("ModifyMaxCost", fields, "max_cost", value)
}

fn life(value: f32, minus: bool) -> Act {
    let fields = json!({
        "_sourceType": "BUFF_OWNER",
        "_isSub": minus,
        "_blackboardKey": "value",
        "_isReachExit": false,
    });
    node("ModifyLifePoint", fields, "value", value)
}

fn add_temporary(value: f32) -> Act {
    let fields = json!({ "_sourceType": "BUFF_OWNER" });
    node("AddTempLifePoint", fields, "life_point", value)
}

fn logs(b: &BattleController, from: usize) -> Vec<(u8, u8, String, u32, f32, f32)> {
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::Log {
            log_type,
            source,
            delta,
            after,
            ..
        } => Some((
            *log_type,
            source.kind,
            source.key.clone(),
            source.uid,
            f32::from_bits(*delta),
            f32::from_bits(*after),
        )),
        _ => None,
    });
    rows.collect()
}
